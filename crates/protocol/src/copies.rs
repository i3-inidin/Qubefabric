//! Orders about single Cubes in backups, and about taking them elsewhere.

use serde::{Deserialize, Serialize};

/// What happens with copies of a Cube.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "order",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum CopyOrder {
    /// Decides what of a Cube belongs into a backup.
    SetBackupScope {
        /// Name of the Cube.
        cube: String,
        /// `everything`, `settings` or `nothing`.
        scope: String,
    },
    /// Starts a Cube from a backup under another name, without connections.
    TryBackup {
        /// Name of the backup.
        backup: String,
        /// Name of the Cube in it.
        cube: String,
        /// Name that it gets.
        name: String,
    },
    /// Writes a Cube into a folder for another server.
    ExportCube {
        /// Name of the Cube.
        cube: String,
        /// Protects its data. **Secret.**
        passphrase: String,
    },
    /// Takes over a Cube from such a folder.
    ImportCube {
        /// Name of the export.
        export: String,
        /// Name that the Cube gets here.
        name: String,
        /// The one it was exported with. **Secret.**
        passphrase: String,
    },
    /// Deletes an export.
    DeleteExport {
        /// Its name.
        export: String,
    },
}
