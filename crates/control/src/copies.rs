//! Orders about single Cubes in backups, and about taking them elsewhere.

use qf_access::Action;
use qf_protocol::CopyOrder;
use qf_types::Failure;

use crate::orders::{Checked, name};

impl<'a> Checked<'a> {
    /// Reads one.
    pub(crate) fn of_copies(order: &'a CopyOrder) -> Result<Self, Failure> {
        match order {
            CopyOrder::SetBackupScope { cube, scope } => {
                let words = vec!["backup-scope", name(cube)?, scope];
                Ok(Self::plain(Action::SetBackup, "backup", words))
            }
            CopyOrder::TryBackup {
                backup,
                cube,
                name: new,
            } => {
                let words = vec!["backup-try", backup, name(cube)?, name(new)?];
                Ok(Self::plain(Action::TryBackup, new, words))
            }
            CopyOrder::ExportCube { cube, passphrase } => {
                let words = vec!["cube-export", name(cube)?];
                let mut order = Self::plain(Action::ExportCube, cube, words);
                order.input = passphrase.as_bytes().into();
                Ok(order)
            }
            CopyOrder::ImportCube {
                export,
                name: new,
                passphrase,
            } => {
                let words = vec!["cube-import", name(export)?, name(new)?];
                let mut order = Self::plain(Action::ImportCube, new, words);
                order.input = passphrase.as_bytes().into();
                Ok(order)
            }
            CopyOrder::DeleteExport { export } => {
                let words = vec!["export-delete", name(export)?];
                Ok(Self::plain(Action::DeleteExport, "exports", words))
            }
        }
    }
}
