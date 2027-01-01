//! What was decided about newer versions, and what the latest look has found.

use std::path::{Path, PathBuf};

use qf_service::DATA;
use qf_types::{ErrorCode, Failure};
use serde::{Deserialize, Serialize};

use super::packages::Package;
use super::source::{COMMIT, Newer};
use crate::care::{load, save};

/// What happens by itself once a day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Choice {
    /// Nobody asks for newer versions.
    Off,
    /// They are shown.
    Show,
    /// They are shown, and there is an alert.
    Tell,
    /// They are installed.
    Install,
}

/// What a person has decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Plan {
    /// About Qubefabric itself.
    pub(super) qubefabric: Choice,
    /// About the packages of the system.
    pub(super) packages: Choice,
}

/// What the latest look has found.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct Found {
    pub(super) looked: u64,
    pub(super) newer: Option<Newer>,
    pub(super) packages: Vec<Package>,
    /// What could not be found out.
    pub(super) failure: Option<String>,
}

impl Plan {
    pub(super) fn load() -> Result<Self, Failure> {
        Ok(load(&place().join("plan.json"))?.unwrap_or(Self {
            qubefabric: Choice::Show,
            packages: Choice::Show,
        }))
    }

    pub(super) fn parse(qubefabric: &str, packages: &str) -> Result<Self, Failure> {
        let read = |text: &str| {
            serde_json::from_value(text.into()).map_err(|_| {
                let text = "please choose one of: off, show, tell, install";
                Failure::new(ErrorCode::Invalid, text)
            })
        };
        let plan = Self {
            qubefabric: read(qubefabric)?,
            packages: read(packages)?,
        };
        if plan.qubefabric == Choice::Install {
            let text = "Qubefabric itself is not updated without a person: off, show or tell";
            return Err(Failure::new(ErrorCode::Invalid, text));
        }
        Ok(plan)
    }

    pub(super) fn save(&self) -> Result<(), Failure> {
        save(&place().join("plan.json"), self)
    }
}

impl Found {
    pub(super) fn load() -> Self {
        let found = load::<Self>(&place().join("found.json"));
        let mut found = found.ok().flatten().unwrap_or_default();
        // It may have been installed in the meantime, in whatever way.
        found.newer = found
            .newer
            .filter(|one| Some(one.commit.as_str()) != COMMIT);
        found
    }

    pub(super) fn save(&self) -> Result<(), Failure> {
        save(&place().join("found.json"), self)
    }

    pub(super) fn security(&self) -> usize {
        self.packages.iter().filter(|one| one.security).count()
    }
}

/// Folder for everything about this.
pub(super) fn place() -> PathBuf {
    Path::new(DATA).join("system")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qubefabric_is_not_updated_without_a_person() {
        assert!(Plan::parse("tell", "install").is_ok());
        assert!(Plan::parse("install", "show").is_err());
        assert!(Plan::parse("show", "some").is_err());
    }
}
