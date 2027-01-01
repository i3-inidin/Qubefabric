//! Asks the public database OSV for known weaknesses of packages.
//!
//! Only names and versions of packages are sent, nothing about the image, the
//! operator or the server. The connection is made by `curl`, a separate
//! program, with the certificates of the system.

mod detail;
mod score;

use std::collections::BTreeSet;
use std::io::Write;
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use qf_supply::{Contents, System, Weakness, Weaknesses};
use qf_types::{ErrorCode, Failure, OrFail};
use serde_json::{Value, json};

pub use detail::{Detail, describe};

const SERVICE: &str = "osv.dev";
const ADDRESS: &str = "https://api.osv.dev/v1/querybatch";
/// Packages per question.
const BATCH: usize = 500;
/// More rounds than any real image needs.
const ROUNDS: usize = 100;

/// A package of every distribution in a version with many known weaknesses.
const OUTDATED: (&str, &str) = ("openssl", "1.0.0-r0");

/// Looks for known weaknesses of everything in the image.
///
/// # Errors
///
/// Fails if the database does not answer or cannot be understood.
pub fn look_up(contents: &Contents) -> Result<Weaknesses, Failure> {
    look_up_with(contents, ask)
}

fn look_up_with(
    contents: &Contents,
    ask: impl Fn(&Value) -> Result<Value, Failure>,
) -> Result<Weaknesses, Failure> {
    let not_checked = |reason: &str| {
        let reason = reason.to_owned();
        Ok(Weaknesses::NotChecked { reason })
    };
    let known = contents.system.as_ref().and_then(collection);
    let Some(collection) = known.filter(|_| !contents.components.is_empty()) else {
        return not_checked("the image has no package list that the database knows");
    };
    // Several packages often come from the same source.
    let sources = contents.components.iter();
    let sources = sources.map(|one| (one.source.as_str(), one.source_version.as_str()));
    let found = search(sources.collect(), &collection, &ask)?;
    // About a release it does not know, the database says nothing as well. In
    // every release it knows, this old version has weaknesses.
    if found.is_empty() && search([OUTDATED].into(), &collection, &ask)?.is_empty() {
        return not_checked("the database does not know this release of the system");
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    Ok(Weaknesses::Checked {
        service: SERVICE.to_owned(),
        at: now.map_or(0, |time| time.as_secs()),
        found,
    })
}

/// Name of the collection in the database for a distribution, if it has one.
#[must_use]
pub fn collection(system: &System) -> Option<String> {
    let mut parts = system.version.split('.');
    match system.id.as_str() {
        "debian" => Some(format!(
            "Debian:{}",
            parts.next().filter(|part| !part.is_empty())?
        )),
        "alpine" => Some(format!("Alpine:v{}.{}", parts.next()?, parts.next()?)),
        _ => None,
    }
}

fn search(
    sources: BTreeSet<(&str, &str)>,
    collection: &str,
    ask: impl Fn(&Value) -> Result<Value, Failure>,
) -> Result<Vec<Weakness>, Failure> {
    let mut open: Vec<(&str, &str, Option<String>)> = sources
        .into_iter()
        .map(|(name, version)| (name, version, None))
        .collect();
    let mut found = BTreeSet::new();
    for _ in 0..ROUNDS {
        if open.is_empty() {
            return Ok(found.into_iter().collect());
        }
        let batch: Vec<_> = open.drain(..open.len().min(BATCH)).collect();
        let questions: Vec<Value> = batch
            .iter()
            .map(|(name, version, page)| {
                let package = json!({ "name": name, "ecosystem": collection });
                let mut question = json!({ "package": package, "version": version });
                if let Some(page) = page {
                    question["page_token"] = json!(page);
                }
                question
            })
            .collect();
        let answer = ask(&json!({ "queries": questions }))?;
        let results = answer["results"].as_array();
        let results = results
            .filter(|results| results.len() == batch.len())
            .ok_or_else(|| misunderstood("the number of answers does not fit"))?;
        for ((name, version, _), result) in batch.into_iter().zip(results) {
            let list: &[Value] = match &result["vulns"] {
                Value::Array(list) => list,
                Value::Null if result.is_object() && result.get("error").is_none() => &[],
                _ => return Err(misunderstood("an answer has an unknown form")),
            };
            for one in list {
                let id = one["id"].as_str();
                found.insert(Weakness {
                    component: name.to_owned(),
                    version: version.to_owned(),
                    id: id
                        .ok_or_else(|| misunderstood("an entry has no name"))?
                        .to_owned(),
                });
            }
            if let Some(page) = result["next_page_token"]
                .as_str()
                .filter(|page| !page.is_empty())
            {
                open.push((name, version, Some(page.to_owned())));
            }
        }
    }
    Err(misunderstood("the answer does not end"))
}

fn misunderstood(why: &str) -> Failure {
    let text = format!("the answer of {SERVICE} was not understood: {why}");
    Failure::new(ErrorCode::Unavailable, text)
}

fn ask(question: &Value) -> Result<Value, Failure> {
    let header = ["--header", "Content-Type: application/json"];
    let rest = ["--data-binary", "@-", ADDRESS];
    let arguments = [header.as_slice(), &rest].concat();
    let data = curl(&arguments, question.to_string().as_bytes())?;
    serde_json::from_slice(&data).map_err(|_| misunderstood("it is no JSON"))
}

/// Runs curl, which reads the input, and returns the answer.
fn curl(arguments: &[&str], input: &[u8]) -> Result<Vec<u8>, Failure> {
    let what = "cannot ask for known weaknesses";
    let mut child = Command::new("/usr/bin/curl")
        .args(["--proto", "=https", "--fail", "--silent", "--show-error"])
        .args(["--max-time", "60", "--retry", "2"])
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .or_fail(ErrorCode::Unavailable, what)?;
    if let Some(mut stdin) = child.stdin.take() {
        // If curl ends early, its exit code tells why.
        let _ = stdin.write_all(input);
    }
    let output = child
        .wait_with_output()
        .or_fail(ErrorCode::Unavailable, what)?;
    if !output.status.success() {
        let reason = String::from_utf8_lossy(&output.stderr);
        let text = format!("{what}: {}", reason.trim());
        return Err(Failure::new(ErrorCode::Unavailable, text));
    }
    Ok(output.stdout)
}

#[cfg(test)]
mod tests {
    use super::*;
    use qf_supply::Component;

    fn contents() -> Contents {
        let one = |name: &str, source: &str| Component {
            name: name.to_owned(),
            version: "2".to_owned(),
            source: source.to_owned(),
            source_version: "1".to_owned(),
        };
        Contents {
            system: Some(System {
                id: "debian".to_owned(),
                version: "13".to_owned(),
                name: "Debian".to_owned(),
            }),
            components: vec![
                one("bash", "bash"),
                one("libssl3", "openssl"),
                one("openssl", "openssl"),
            ],
        }
    }

    #[test]
    fn every_source_is_asked_once_and_all_pages_are_read() {
        let found = look_up_with(&contents(), |question| {
            let results = question["queries"].as_array().unwrap().iter().map(|one| {
                assert_eq!(one["package"]["ecosystem"], "Debian:13");
                assert_eq!(one["version"], "1");
                match (one["package"]["name"].as_str(), one.get("page_token")) {
                    (Some("openssl"), None) => {
                        json!({ "vulns": [{ "id": "A" }], "next_page_token": "more" })
                    }
                    (Some("openssl"), Some(_)) => json!({ "vulns": [{ "id": "B" }] }),
                    _ => json!({}),
                }
            });
            Ok(json!({ "results": results.collect::<Vec<_>>() }))
        });
        let Weaknesses::Checked { found, .. } = found.unwrap() else {
            panic!("it was checked");
        };
        let ids: Vec<String> = found.into_iter().map(|one| one.id).collect();
        assert_eq!(ids, ["A", "B"]);
    }

    #[test]
    fn an_answer_that_does_not_fit_is_not_taken_for_no_weakness() {
        for answer in [
            json!({}),
            json!({ "results": [] }),
            json!({ "results": [{ "vulns": [{}] }, {}] }),
            json!({ "results": [{ "vulns": "none" }, {}] }),
            json!({ "results": [{ "error": "too busy" }, {}] }),
            json!({ "results": [null, null] }),
        ] {
            assert!(look_up_with(&contents(), |_| Ok(answer.clone())).is_err());
        }
    }

    #[test]
    fn silence_about_an_unknown_release_is_not_taken_for_no_weakness() {
        let look_up = |known: bool| {
            let result = look_up_with(&contents(), |question| {
                let answer = |one: &Value| {
                    if known && one["version"] == OUTDATED.1 {
                        json!({ "vulns": [{ "id": "OLD" }] })
                    } else {
                        json!({})
                    }
                };
                let results = question["queries"].as_array().unwrap().iter().map(answer);
                Ok(json!({ "results": results.collect::<Vec<_>>() }))
            });
            result.unwrap()
        };
        assert!(matches!(look_up(false), Weaknesses::NotChecked { .. }));
        // Nothing known about these packages, and the old one is not listed.
        assert!(matches!(look_up(true), Weaknesses::Checked { found, .. } if found.is_empty()));
    }

    #[test]
    fn an_unknown_system_is_named_as_not_checked() {
        let mut unknown = contents();
        unknown.system = None;
        assert!(matches!(
            look_up(&unknown).unwrap(),
            Weaknesses::NotChecked { .. }
        ));
        let system = |id: &str, version: &str| System {
            id: id.to_owned(),
            version: version.to_owned(),
            name: String::new(),
        };
        assert_eq!(
            collection(&system("alpine", "3.22.1")).unwrap(),
            "Alpine:v3.22"
        );
        assert!(collection(&system("debian", "")).is_none());
    }
}
