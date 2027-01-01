//! Orders about the care for Cubes that run.

use serde::{Deserialize, Serialize};

/// Known weaknesses, newer versions, strange behavior.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "order",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum CareOrder {
    /// Decides what happens by itself. What is missing stays as it is.
    SetCare {
        /// Name of the Cube.
        cube: String,
        /// Newer versions of its image: `show`, `tell` or `install`.
        #[serde(default)]
        versions: Option<String>,
        /// Which weaknesses matter: `low`, `medium`, `high` or `critical`.
        #[serde(default)]
        severity: Option<String>,
        /// What happens then: `off`, `tell`, `limit`, `separate` or `isolate`.
        #[serde(default)]
        weakness: Option<String>,
        /// The same if it does something strange.
        #[serde(default)]
        behavior: Option<String>,
        /// The same if it can be reached from the internet and has such a weakness.
        #[serde(default)]
        attack: Option<String>,
        /// Name at the registry, if that asks for one.
        #[serde(default)]
        account: Option<String>,
        /// The secret with its password.
        #[serde(default)]
        secret: Option<String>,
    },
    /// Decides when all images are checked.
    SetCarePlan {
        /// Time of day, or `off`.
        time: String,
    },
    /// Checks them now.
    CheckImages {},
    /// Fetches, accepts and installs the newer version of the image of a Cube.
    InstallNewest {
        /// Name of the Cube.
        cube: String,
    },
    /// Somebody knows about everything that was found.
    NoteFindings {
        /// Name of the Cube.
        cube: String,
    },
}
