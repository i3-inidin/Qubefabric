//! What is known about the images of running Cubes.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use qf_runtime::{Cube, Manifest, manifest};
use qf_supply::{Acceptance, Weaknesses};
use qf_types::{Digest, ErrorCode, Failure, Id, now, printable};
use qf_weakness::Detail;
use serde::{Deserialize, Serialize};

use super::settings::{Severity, load, place, save};

/// A weakness of an image.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Known {
    /// Its public name.
    pub id: String,
    /// The source of the package, and its version.
    pub component: String,
    pub version: String,
    /// How severe it is in tenths, if somebody has rated it.
    pub score: Option<u8>,
    /// What it is about.
    pub about: String,
    /// Since which version the package does not have it any more.
    pub fixed: Option<String>,
    /// When this server learned of it.
    pub since: u64,
    /// Somebody knows about it: when the image was accepted, or since then.
    pub noted: bool,
}

/// What the latest checks of an image have found.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Seen {
    /// Where it came from.
    pub source: String,
    /// When its weaknesses were last compared.
    pub checked: Option<u64>,
    /// Why that was not possible the last time.
    pub failure: Option<String>,
    /// Why it never is with this image.
    pub unclear: Option<String>,
    /// All of them.
    pub found: Vec<Known>,
    /// What the registry has under its name now.
    pub newest: Option<String>,
    /// Why nobody knows that.
    pub trouble: Option<String>,
}

/// What `qf-images` writes. It has no rights, so nothing of it is trusted.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Answer {
    weaknesses: Option<Weaknesses>,
    weakness_failure: Option<String>,
    details: Option<Vec<Detail>>,
    detail_failure: Option<String>,
    newest: Option<String>,
    newest_failure: Option<String>,
}

fn file(image: &Digest) -> PathBuf {
    place().join("images").join(format!("{}.json", image.hex()))
}

/// The image of a Cube.
pub fn image(cube: &Cube) -> Result<Digest, Failure> {
    Ok(Manifest::parse(manifest(cube)?.as_bytes())?.image)
}

impl Seen {
    /// What is known about an image. Nothing if nobody has looked yet.
    pub fn of(image: &Digest) -> Result<Option<Self>, Failure> {
        load(&file(image))
    }

    /// Keeps it.
    pub fn save(&self, image: &Digest) -> Result<(), Failure> {
        save(&file(image), self)
    }

    /// Adds what was found now.
    pub fn learn(mut self, acceptance: &Acceptance, answer: Answer) -> Self {
        let plain = |text: &str| printable(text).replace('\n', " ");
        self.source.clone_from(&acceptance.source);
        if let Some(newest) = answer.newest.filter(|one| Digest::parse(one).is_ok()) {
            self.newest = Some(newest);
        }
        self.trouble = answer.newest_failure.as_deref().map(plain);
        self.failure = answer.weakness_failure.as_deref().map(plain);
        let found = match answer.weaknesses {
            Some(Weaknesses::Checked { found, .. }) => found,
            Some(Weaknesses::NotChecked { reason }) => {
                self.unclear = Some(plain(&reason));
                self.checked = Some(now());
                return self;
            }
            None => return self,
        };
        // They were shown to the person who has accepted the image.
        let shown = match &acceptance.weaknesses {
            Weaknesses::Checked { found, .. } => found.as_slice(),
            Weaknesses::NotChecked { .. } => &[],
        };
        let first = self.checked.is_none();
        self.unclear = None;
        let details = answer.details.unwrap_or_default().into_iter();
        let details: BTreeMap<String, Detail> = details.map(|one| (one.id.clone(), one)).collect();
        let before = std::mem::take(&mut self.found);
        for one in found {
            let same = |known: &&Known| known.id == one.id && known.component == one.component;
            if let Some(known) = before.iter().find(same) {
                self.found.push(known.clone());
                continue;
            }
            let detail = details.get(&one.id);
            self.found.push(Known {
                score: detail.and_then(|detail| detail.score),
                about: detail.map_or_else(String::new, |detail| plain(&detail.about)),
                fixed: detail.and_then(|detail| detail.fixed.get(&one.component).map(|v| plain(v))),
                since: now(),
                noted: first && shown.iter().any(|seen| seen.id == one.id),
                id: plain(&one.id),
                component: plain(&one.component),
                version: plain(&one.version),
            });
        }
        let worst = |one: &Known| std::cmp::Reverse(one.score);
        self.found.sort_by_key(worst);
        self.checked = Some(now());
        // Without them it is not known how severe the new ones are.
        self.failure = answer.detail_failure.as_deref().map(plain);
        self
    }

    /// The weaknesses that matter and that nobody knows about yet.
    pub fn open(&self, severity: Severity) -> Vec<&Known> {
        let open = self.found.iter().filter(|one| !one.noted);
        open.filter(|one| severity.includes(one.score)).collect()
    }

    /// The same in one line, if there are any.
    pub fn summary(&self, severity: Severity) -> Option<String> {
        let open = self.open(severity);
        let first = open.first()?;
        let more = match open.len() - 1 {
            0 => String::new(),
            count => format!(" and {count} more"),
        };
        let score = first.score.map_or_else(String::new, |score| {
            format!(", {}.{} of 10", score / 10, score % 10)
        });
        Some(format!(
            "a weakness has become known in {}: {}{score}{more}",
            first.component, first.id
        ))
    }

    /// Another image that the registry has under the same name.
    pub fn newer(&self, image: &Digest) -> Option<Digest> {
        let newest = Digest::parse(self.newest.as_ref()?).ok()?;
        (newest != *image).then_some(newest)
    }
}

/// How the latest installation of a newer version went. Lies with the Cube.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Attempt {
    /// The version. It is not tried again by itself.
    pub image: Option<String>,
    pub at: u64,
    /// Why it did not work.
    pub failure: Option<String>,
}

impl Attempt {
    fn file(cube: &Id) -> PathBuf {
        place().join("attempts").join(format!("{cube}.json"))
    }

    pub fn of(cube: &Id) -> Self {
        load(&Self::file(cube)).ok().flatten().unwrap_or_default()
    }

    pub fn save(&self, cube: &Id) -> Result<(), Failure> {
        save(&Self::file(cube), self)
    }

    pub fn forget(cube: &Id) {
        let _ = fs::remove_file(Self::file(cube));
    }
}

/// Somebody knows about everything that was found in the image of this Cube.
pub fn note(cube: &Cube) -> Result<usize, Failure> {
    let image = image(cube)?;
    let Some(mut seen) = Seen::of(&image)? else {
        return Ok(0);
    };
    let open = seen.found.iter_mut().filter(|one| !one.noted);
    let count = open.map(|one| one.noted = true).count();
    seen.save(&image)?;
    Ok(count)
}

/// Removes what is known about images that nobody uses any more.
pub fn tidy(used: &[&Digest]) {
    let used: Vec<String> = used.iter().map(|image| image.hex().to_string()).collect();
    for folder in ["images", "packages"] {
        let entries = fs::read_dir(place().join(folder));
        for entry in entries.into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !used.iter().any(|image| name.starts_with(image)) {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
}

/// Nothing is known about a newer version.
pub fn no_newer() -> Failure {
    let text = "no newer version of its image is known. To look for one: qf image check";
    Failure::new(ErrorCode::Conflict, text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use qf_supply::Weakness;

    fn weakness(id: &str) -> Weakness {
        Weakness {
            component: "openssl".to_owned(),
            version: "1".to_owned(),
            id: id.to_owned(),
        }
    }

    fn checked(ids: &[&str]) -> Weaknesses {
        Weaknesses::Checked {
            service: "test".to_owned(),
            at: 0,
            found: ids.iter().map(|id| weakness(id)).collect(),
        }
    }

    fn answer(ids: &[&str]) -> Answer {
        let details = ids.iter().map(|id| Detail {
            id: (*id).to_owned(),
            score: Some(95),
            about: String::new(),
            fixed: [("openssl".to_owned(), "2".to_owned())].into(),
        });
        Answer {
            weaknesses: Some(checked(ids)),
            weakness_failure: None,
            details: Some(details.collect()),
            detail_failure: None,
            newest: None,
            newest_failure: None,
        }
    }

    #[test]
    fn only_what_nobody_has_seen_matters() {
        let acceptance = Acceptance {
            version: 1,
            image: String::new(),
            source: "a".to_owned(),
            claims: BTreeMap::new(),
            components: String::new(),
            packages: 1,
            system: None,
            weaknesses: checked(&["old"]),
        };
        let first = Seen::default().learn(&acceptance, answer(&["old"]));
        assert!(first.open(Severity::Low).is_empty());
        let second = first.learn(&acceptance, answer(&["new", "old"]));
        let open = second.open(Severity::Critical);
        assert_eq!(open.len(), 1);
        assert_eq!(open[0].fixed.as_deref(), Some("2"));
        assert!(
            second
                .summary(Severity::High)
                .unwrap()
                .contains("openssl: new, 9.5")
        );
        // What does not apply any more is gone.
        let third = second.learn(&acceptance, answer(&["old"]));
        assert_eq!(third.found.len(), 1);
    }
}
