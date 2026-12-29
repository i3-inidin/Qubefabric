//! Asks the public database OSV for known weaknesses of packages.
//!
//! Only names and versions of packages are sent, nothing about the image, the
//! operator or the server. The connection is made by `curl`, a separate
//! program, with the certificates of the system.

use std::collections::BTreeSet;
use std::io::Write;
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use qf_supply::{Contents, System, Weakness, Weaknesses};
use qf_types::{ErrorCode, Failure, OrFail};
use serde_json::{Value, json};

const SERVICE: &str = "osv.dev";
const ADDRESS: &str = "https://api.osv.dev/v1/querybatch";
/// Packages per question.
const BATCH: usize = 500;
/// More rounds than any real image needs.
const ROUNDS: usize = 100;

/// Looks for known weaknesses of everything in the image.
pub fn look_up(contents: &Contents) -> Result<Weaknesses, Failure> {
    let known = contents.system.as_ref().and_then(collection);
    let Some(collection) = known.filter(|_| !contents.components.is_empty()) else {
        let reason = "the image has no package list that the database knows".to_owned();
        return Ok(Weaknesses::NotChecked { reason });
    };
    let found = search(contents, &collection, ask)?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    Ok(Weaknesses::Checked {
        service: SERVICE.to_owned(),
        at: now.map_or(0, |time| time.as_secs()),
        found,
    })
}

/// Name of the collection for a distribution.
fn collection(system: &System) -> Option<String> {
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
    contents: &Contents,
    collection: &str,
    ask: impl Fn(&Value) -> Result<Value, Failure>,
) -> Result<Vec<Weakness>, Failure> {
    // Several packages often come from the same source.
    let sources: BTreeSet<(&str, &str)> = contents
        .components
        .iter()
        .map(|one| (one.source.as_str(), one.source_version.as_str()))
        .collect();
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
            for one in result["vulns"].as_array().into_iter().flatten() {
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
    let what = "cannot ask for known weaknesses. To accept the image without that, add --offline";
    let mut child = Command::new("/usr/bin/curl")
        .args(["--proto", "=https", "--fail", "--silent", "--show-error"])
        .args(["--max-time", "60", "--retry", "2"])
        .args(["--header", "Content-Type: application/json"])
        .args(["--data-binary", "@-", ADDRESS])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .or_fail(ErrorCode::Unavailable, what)?;
    if let Some(mut stdin) = child.stdin.take() {
        // If curl ends early, its exit code tells why.
        let _ = stdin.write_all(question.to_string().as_bytes());
    }
    let output = child
        .wait_with_output()
        .or_fail(ErrorCode::Unavailable, what)?;
    if !output.status.success() {
        let reason = String::from_utf8_lossy(&output.stderr);
        let text = format!("{what}: {}", reason.trim());
        return Err(Failure::new(ErrorCode::Unavailable, text));
    }
    serde_json::from_slice(&output.stdout).map_err(|_| misunderstood("it is no JSON"))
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
        let found = search(&contents(), "Debian:13", |question| {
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
        let ids: Vec<String> = found.unwrap().into_iter().map(|one| one.id).collect();
        assert_eq!(ids, ["A", "B"]);
    }

    #[test]
    fn an_answer_that_does_not_fit_is_not_taken_for_no_weakness() {
        for answer in [
            json!({}),
            json!({ "results": [] }),
            json!({ "results": [{ "vulns": [{}] }, {}] }),
        ] {
            assert!(search(&contents(), "Debian:13", |_| Ok(answer.clone())).is_err());
        }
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
