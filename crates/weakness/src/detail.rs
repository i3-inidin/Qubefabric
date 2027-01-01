//! What the database says about a single weakness.

use std::collections::{BTreeMap, BTreeSet};

use qf_types::{ErrorCode, Failure, OrFail};
use serde::{Deserialize, Serialize};
use serde_json::{Deserializer, Value};

use crate::score::score;
use crate::{curl, misunderstood};

const ADDRESS: &str = "https://api.osv.dev/v1/vulns/";
/// Entries that one connection fetches.
const BATCH: usize = 200;
/// Longest description that is kept, in characters.
const LONGEST: usize = 300;

/// One weakness.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Detail {
    /// Its public name.
    pub id: String,
    /// How severe it is in tenths, from 0 to 100, if somebody has rated it.
    pub score: Option<u8>,
    /// What it is about.
    pub about: String,
    /// Since which version a package does not have it any more.
    pub fixed: BTreeMap<String, String>,
}

/// Asks for these weaknesses. Entries that are missing in the database are missing
/// in the result as well.
///
/// # Errors
///
/// Fails if the database does not answer.
pub fn describe(ids: &BTreeSet<String>, collection: &str) -> Result<Vec<Detail>, Failure> {
    let plain = |id: &&String| {
        id.chars()
            .all(|one| one.is_ascii_alphanumeric() || matches!(one, '-' | '.' | '_' | ':'))
    };
    let ids: Vec<&String> = ids.iter().filter(plain).collect();
    let mut all = Vec::new();
    for batch in ids.chunks(BATCH) {
        let addresses = batch.iter().map(|id| format!("url = \"{ADDRESS}{id}\"\n"));
        let addresses: String = addresses.collect();
        let data = curl(&["--config", "-"], addresses.as_bytes())?;
        for entry in Deserializer::from_slice(&data).into_iter::<Value>() {
            let entry = entry.or_fail(ErrorCode::Unavailable, "entry of the database")?;
            // An answer without a name says that there is no such entry.
            if entry["id"].is_string() {
                all.push(read(&entry, collection)?);
            }
        }
    }
    Ok(all)
}

fn read(entry: &Value, collection: &str) -> Result<Detail, Failure> {
    let id = entry["id"].as_str();
    let id = id.ok_or_else(|| misunderstood("an entry has no name"))?;
    let list = |value: &Value| value.as_array().cloned().unwrap_or_default();
    let ratings = list(&entry["severity"]);
    let scores = ratings
        .iter()
        .filter_map(|one| score(one["score"].as_str()?));
    let text = entry["summary"].as_str().or(entry["details"].as_str());
    let text = text.unwrap_or_default().replace(char::is_control, " ");
    let mut about: String = text.chars().take(LONGEST).collect();
    if text.chars().count() > LONGEST {
        about.push('…');
    }
    let mut fixed = BTreeMap::new();
    for one in list(&entry["affected"]) {
        if one["package"]["ecosystem"] != collection {
            continue;
        }
        let ranges = list(&one["ranges"]);
        let events = ranges.iter().flat_map(|range| list(&range["events"]));
        let mut all = events.filter_map(|event| Some(event["fixed"].as_str()?.to_owned()));
        if let (Some(name), Some(version)) = (one["package"]["name"].as_str(), all.next_back()) {
            fixed.insert(name.to_owned(), version);
        }
    }
    Ok(Detail {
        id: id.to_owned(),
        score: scores.max(),
        about,
        fixed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_entry_says_how_severe_it_is_and_what_helps() {
        let place = |collection: &str, version: &str| {
            json!({
                "package": { "name": "openssl", "ecosystem": collection },
                "ranges": [{ "events": [{ "introduced": "0" }, { "fixed": version }] }],
            })
        };
        let entry = json!({
            "id": "DEBIAN-CVE-1",
            "details": "a\nb",
            "severity": [{ "type": "CVSS_V3",
                "score": "CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:U/C:H/I:H/A:H" }],
            "affected": [place("Debian:12", "3.0"), place("Debian:13", "3.3.2-1")],
        });
        let detail = read(&entry, "Debian:13").unwrap();
        assert_eq!(detail.score, Some(98));
        assert_eq!(detail.about, "a b");
        assert_eq!(detail.fixed["openssl"], "3.3.2-1");
        assert!(read(&json!({}), "Debian:13").is_err());
    }
}
