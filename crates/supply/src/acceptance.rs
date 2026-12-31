//! What the operator signs when accepting an image.

use std::collections::BTreeMap;

use qf_types::{Digest, ErrorCode, Failure, OrFail, date, is_visible};
use serde::{Deserialize, Serialize};

/// Longest text from outside that is shown to people.
const LONGEST: usize = 500;

/// Documents that the operator has taken over an image from elsewhere, with
/// everything that was known about it at that moment.
///
/// It does not prove who built the image. It says so whenever it is shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Acceptance {
    /// Format of this document.
    pub version: u32,
    /// Digest of the image.
    pub image: String,
    /// Where the operator got it from, in their own words.
    pub source: String,
    /// What the image says about its own origin. Anybody could write that.
    pub claims: BTreeMap<String, String>,
    /// Checksum of the component list next to this document.
    pub components: String,
    /// Number of packages in it.
    pub packages: usize,
    /// Name of the distribution inside the image.
    pub system: Option<String>,
    /// Known weaknesses at that time. They never prevent a start by themselves.
    pub weaknesses: Weaknesses,
}

/// The result of looking for known weaknesses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "state",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Weaknesses {
    /// Nobody has looked.
    NotChecked {
        /// Why not.
        reason: String,
    },
    /// Somebody has looked.
    Checked {
        /// Who was asked.
        service: String,
        /// When, in seconds since 1970.
        at: u64,
        /// Everything that was found.
        found: Vec<Weakness>,
    },
}

/// A known weakness of a package.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Weakness {
    /// The source of the package.
    pub component: String,
    /// Its version.
    pub version: String,
    /// Public name of the weakness.
    pub id: String,
}

impl Acceptance {
    /// Everything the operator should know before deciding.
    #[must_use]
    pub fn details(&self) -> String {
        let mut text = self.to_string();
        if let Weaknesses::Checked { found, .. } = &self.weaknesses {
            let mut counts = BTreeMap::new();
            for one in found {
                *counts.entry((&one.component, &one.version)).or_insert(0) += 1;
            }
            for ((name, version), count) in counts {
                text = format!("{text}\n          {count:>4} in {name} {version}");
            }
        }
        for (name, value) in &self.claims {
            text = format!("{text}\nClaims    {name} = {value}");
        }
        text
    }

    /// Reads a document whose signature has been checked.
    pub(crate) fn read(data: &[u8], image: &Digest) -> Result<Self, Failure> {
        let what = "acceptance of the image";
        let document: Self = serde_json::from_slice(data).or_fail(ErrorCode::Invalid, what)?;
        document.check()?;
        if document.version != 1 || document.image != image.to_string() {
            let text = "the acceptance belongs to another image or another format";
            return Err(Failure::new(ErrorCode::Denied, text));
        }
        Ok(document)
    }

    /// Texts from outside must not be able to imitate other lines.
    pub(crate) fn check(&self) -> Result<(), Failure> {
        let mut texts = vec![&self.source];
        texts.extend(&self.system);
        texts.extend(self.claims.iter().flat_map(|(name, value)| [name, value]));
        match &self.weaknesses {
            Weaknesses::NotChecked { reason } => texts.push(reason),
            Weaknesses::Checked { service, found, .. } => {
                texts.push(service);
                texts.extend(
                    found
                        .iter()
                        .flat_map(|one| [&one.component, &one.version, &one.id]),
                );
            }
        }
        if self.source.trim().is_empty() {
            let text = "please say where the image comes from";
            return Err(Failure::new(ErrorCode::MissingProof, text));
        }
        if texts.into_iter().any(|text| !is_plain(text)) {
            let text = "the acceptance contains a text that is too long or has control characters";
            return Err(Failure::new(ErrorCode::Invalid, text));
        }
        Ok(())
    }
}

pub(crate) fn is_plain(text: &str) -> bool {
    text.len() <= LONGEST && text.chars().all(is_visible)
}

impl std::fmt::Display for Acceptance {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writeln!(f, "Origin    {}", self.source)?;
        writeln!(
            f,
            "          as stated by the operator, not proven by its maker"
        )?;
        let system = self.system.as_deref().unwrap_or("an unknown system");
        if self.packages == 0 {
            writeln!(
                f,
                "Contains  {system}, no package list found, content unknown"
            )?;
        } else {
            writeln!(f, "Contains  {system}, {} packages", self.packages)?;
        }
        match &self.weaknesses {
            Weaknesses::NotChecked { reason } => write!(f, "Weakness  NOT CHECKED, {reason}"),
            Weaknesses::Checked { service, at, found } => {
                let day = date(*at);
                let day = day.split(' ').next().unwrap_or_default();
                write!(
                    f,
                    "Weakness  {} known on {day}, asked {service}",
                    found.len()
                )
            }
        }
    }
}
