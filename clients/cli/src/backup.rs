//! Commands about backups.

use qf_protocol::{Command, CopyOrder, Order};

use crate::command::{Action, Draft, unknown};
use crate::upkeep::plain;

/// Everything about backups.
pub fn backup(words: &[&str]) -> Action {
    let restore = |backup: &str, cube: Option<&str>| {
        plain(Order::Restore {
            backup: backup.to_owned(),
            cube: cube.map(str::to_owned),
        })
    };
    match words {
        ["list"] => Action::Ask(Command::Backups),
        ["set", folder, rest @ ..] if !folder.starts_with("--") => set(folder, rest),
        ["off"] => plain(Order::ClearBackup),
        ["now"] => plain(Order::BackUp),
        ["cancel"] => plain(Order::CancelBackup),
        ["restore", backup] => restore(backup, None),
        ["restore", backup, "--cube", cube] => restore(backup, Some(cube)),
        ["scope", cube, scope] => copies(CopyOrder::SetBackupScope {
            cube: (*cube).to_owned(),
            scope: (*scope).to_owned(),
        }),
        ["try", backup, cube, "--as", name] => copies(CopyOrder::TryBackup {
            backup: (*backup).to_owned(),
            cube: (*cube).to_owned(),
            name: (*name).to_owned(),
        }),
        words => elsewhere(words),
    }
}

fn copies(order: CopyOrder) -> Action {
    plain(Order::Copies(order))
}

/// Takes a Cube to another server. The passphrase is asked for later.
fn elsewhere(words: &[&str]) -> Action {
    let passphrase = String::new();
    match words {
        ["export", cube] => Action::Change(Draft::Locked(CopyOrder::ExportCube {
            cube: (*cube).to_owned(),
            passphrase,
        })),
        ["import", export, "--as", name] => Action::Change(Draft::Locked(CopyOrder::ImportCube {
            export: (*export).to_owned(),
            name: (*name).to_owned(),
            passphrase,
        })),
        ["delete-export", export] => copies(CopyOrder::DeleteExport {
            export: (*export).to_owned(),
        }),
        _ => unknown(),
    }
}

fn set(folder: &str, rest: &[&str]) -> Action {
    let (mut time, mut kept) = ("02:30", "14");
    let (mut weeks, mut months) = ("0", "0");
    for pair in rest.chunks(2) {
        match pair {
            ["--at", value] => time = value,
            ["--keep", value] => kept = value,
            ["--weeks", value] => weeks = value,
            ["--months", value] => months = value,
            _ => return unknown(),
        }
    }
    plain(Order::SetBackup {
        folder: folder.to_owned(),
        time: time.to_owned(),
        kept: kept.to_owned(),
        weeks: weeks.to_owned(),
        months: months.to_owned(),
    })
}
