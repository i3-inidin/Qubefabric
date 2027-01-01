//! What people have decided about the care for Cubes that run.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use qf_runtime::{Cube, Measure, Safe};
use qf_service::{DATA, store};
use qf_types::{ErrorCode, Failure, Id, OrFail, now};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::kms::Vault;

const WHAT: &str = "care for Cubes";

/// What happens with a newer version of an image.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Versions {
    /// It is shown with the Cube.
    Show,
    /// There is an alert as well.
    Tell,
    /// It is installed by itself.
    Install,
}

/// From which severity on a weakness matters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Severity {
    /// Every one, also those that nobody has rated.
    Low,
    /// From 4.0 on.
    Medium,
    /// From 7.0 on.
    High,
    /// From 9.0 on.
    Critical,
}

/// What happens by itself when something is noticed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Reaction {
    /// Nothing.
    Off,
    /// An alert.
    Tell,
    /// The Cube is cut off as well.
    Limit,
    /// The same, further.
    Separate,
    /// The same, completely.
    Isolate,
}

/// The decisions about one Cube.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Care {
    /// Newer versions of its image.
    pub versions: Versions,
    /// Which weaknesses matter.
    pub severity: Severity,
    /// What happens if there is a new one of these.
    pub weakness: Reaction,
    /// What happens if the Cube does something strange.
    pub behavior: Reaction,
    /// The same if that looks like an attack: it can be reached from the internet, and
    /// its image has a weakness that matters.
    #[serde(default = "isolate")]
    pub attack: Reaction,
    /// Name at the registry, empty if it does not ask for one.
    pub account: String,
    /// The secret with its password.
    pub secret: String,
}

/// The same with gaps. What is missing stays as it is.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Wish {
    versions: Option<Versions>,
    severity: Option<Severity>,
    weakness: Option<Reaction>,
    behavior: Option<Reaction>,
    attack: Option<Reaction>,
    account: Option<String>,
    secret: Option<String>,
}

/// When all images are checked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Plan {
    /// Time of day, or nothing if they are not.
    pub time: Option<String>,
    /// When that was decided.
    pub since: u64,
}

const fn isolate() -> Reaction {
    Reaction::Isolate
}

impl Default for Care {
    fn default() -> Self {
        Self {
            versions: Versions::Show,
            severity: Severity::Critical,
            weakness: Reaction::Tell,
            behavior: Reaction::Tell,
            attack: isolate(),
            account: String::new(),
            secret: String::new(),
        }
    }
}

impl Default for Plan {
    fn default() -> Self {
        Self {
            time: Some("04:10".to_owned()),
            since: 0,
        }
    }
}

impl Severity {
    /// Whether a weakness with this score in tenths matters.
    pub fn includes(self, score: Option<u8>) -> bool {
        let least = match self {
            Self::Low => return true,
            Self::Medium => 40,
            Self::High => 70,
            Self::Critical => 90,
        };
        score.is_some_and(|score| score >= least)
    }

    const fn words(self) -> &'static str {
        match self {
            Self::Low => "every weakness",
            Self::Medium => "a weakness of 4.0 or more",
            Self::High => "a weakness of 7.0 or more",
            Self::Critical => "a weakness of 9.0 or more",
        }
    }
}

impl Reaction {
    /// How far the Cube is cut off, if at all.
    pub const fn measure(self) -> Option<Measure> {
        match self {
            Self::Off | Self::Tell => None,
            Self::Limit => Some(Measure::Limit),
            Self::Separate => Some(Measure::Separate),
            Self::Isolate => Some(Measure::Isolate),
        }
    }

    const fn words(self) -> &'static str {
        match self {
            Self::Off => "nothing happens",
            Self::Tell => "there is an alert",
            Self::Limit => "there is an alert, and the Cube gets no new connections",
            Self::Separate => "there is an alert, and the Cube loses all connections",
            Self::Isolate => "there is an alert, and the Cube is frozen without connections",
        }
    }
}

impl Care {
    /// What applies to this Cube.
    pub fn of(cube: &Id) -> Result<Self, Failure> {
        Ok(load(&file(cube))?.unwrap_or_default())
    }

    /// The present decisions with these changes.
    pub fn with(cube: &Cube, changes: &[u8]) -> Result<Self, Failure> {
        if !cube.exists() {
            let text = format!("there is no cube {}", cube.name());
            return Err(Failure::new(ErrorCode::Invalid, text));
        }
        let wish: Wish = serde_json::from_slice(changes).map_err(|_| {
            let text = "please choose versions: show, tell, install; severity: low, medium, high, \
                        critical; weakness, behavior and attack: off, tell, limit, separate, isolate";
            Failure::new(ErrorCode::Invalid, text)
        })?;
        let present = Self::of(cube.name())?;
        let care = Self {
            versions: wish.versions.unwrap_or(present.versions),
            severity: wish.severity.unwrap_or(present.severity),
            weakness: wish.weakness.unwrap_or(present.weakness),
            behavior: wish.behavior.unwrap_or(present.behavior),
            attack: wish.attack.unwrap_or(present.attack),
            account: wish.account.unwrap_or(present.account),
            secret: wish.secret.unwrap_or(present.secret),
        };
        care.login()?;
        Ok(care)
    }

    /// Name and password for the registry.
    pub fn login(&self) -> Result<Option<(String, String)>, Failure> {
        if self.account.is_empty() {
            return Ok(None);
        }
        let secret = Id::parse(&self.secret);
        let secret = secret.or_fail(ErrorCode::Invalid, "secret with the password")?;
        Ok(Some((self.account.clone(), Vault.secret(&secret)?)))
    }

    /// Keeps them.
    pub fn save(&self, cube: &Id) -> Result<(), Failure> {
        save(&file(cube), self)
    }
}

impl std::fmt::Display for Care {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let versions = match self.versions {
            Versions::Show => "shown with the Cube, a person installs them",
            Versions::Tell => "there is an alert, a person installs them",
            Versions::Install => {
                "fetched, accepted with the key of this server and installed by themselves"
            }
        };
        writeln!(f, "Versions  newer ones of its image: {versions}")?;
        let (severity, weakness) = (self.severity.words(), self.weakness.words());
        writeln!(f, "Weakness  if {severity} becomes known: {weakness}")?;
        writeln!(
            f,
            "Behavior  if it does something strange: {}",
            self.behavior.words()
        )?;
        write!(
            f,
            "Attack    if it then has such a weakness and can be reached from the internet:\n\
             \u{20}         {}",
            self.attack.words()
        )?;
        if !self.account.is_empty() {
            write!(
                f,
                "\nRegistry  as {}, with the secret {}",
                self.account, self.secret
            )?;
        }
        Ok(())
    }
}

impl Plan {
    /// What applies.
    pub fn load() -> Result<Self, Failure> {
        Ok(load(&place().join("plan.json"))?.unwrap_or_default())
    }

    /// Every day at this time, or never with the word `off`.
    pub fn parse(time: &str) -> Result<Self, Failure> {
        let time = match time {
            "off" => None,
            time if crate::backup::is_time(time) => Some(time.to_owned()),
            _ => {
                let text = "a time of day looks like this: 04:10. Or: off";
                return Err(Failure::new(ErrorCode::Invalid, text));
            }
        };
        let since = now();
        Ok(Self { time, since })
    }

    /// Keeps it.
    pub fn save(&self) -> Result<(), Failure> {
        save(&place().join("plan.json"), self)
    }
}

/// Folder with everything about this.
pub fn place() -> PathBuf {
    Path::new(DATA).join("care")
}

fn file(cube: &Id) -> PathBuf {
    place().join("cubes").join(format!("{cube}.json"))
}

/// Reads a file, if it is there.
pub fn load<T: DeserializeOwned>(file: &Path) -> Result<Option<T>, Failure> {
    match fs::read(file) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        data => {
            let data = data.or_fail(ErrorCode::Unavailable, WHAT)?;
            let content = serde_json::from_slice(&data);
            content.or_fail(ErrorCode::UnknownOutcome, WHAT).map(Some)
        }
    }
}

/// Replaces a file.
pub fn save(file: &Path, content: &impl Serialize) -> Result<(), Failure> {
    let data = serde_json::to_vec(content).or_fail(ErrorCode::Invalid, WHAT)?;
    let folder = file.parent().unwrap_or(Path::new(DATA));
    fs::create_dir_all(folder)
        .and_then(|()| store(file, &data))
        .or_fail(ErrorCode::Unavailable, WHAT)
}

/// Nobody needs this any more.
pub fn forget(cube: &Id) {
    let _ = fs::remove_file(file(cube));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn severities_include_what_is_worse() {
        assert!(Severity::Critical.includes(Some(98)));
        assert!(!Severity::Critical.includes(Some(89)));
        assert!(Severity::Medium.includes(Some(40)));
        assert!(!Severity::High.includes(None));
        assert!(Severity::Low.includes(None));
    }
}
