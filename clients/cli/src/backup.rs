//! Commands about backups.

use qf_protocol::{Command, Order};

use crate::command::{Action, unknown};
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
        _ => unknown(),
    }
}

fn set(folder: &str, rest: &[&str]) -> Action {
    let (mut time, mut kept) = ("02:30", "14");
    for pair in rest.chunks(2) {
        match pair {
            ["--at", value] => time = value,
            ["--keep", value] => kept = value,
            _ => return unknown(),
        }
    }
    plain(Order::SetBackup {
        folder: folder.to_owned(),
        time: time.to_owned(),
        kept: kept.to_owned(),
    })
}
