//! Commands about disks, partitions, volumes and the folder for backups and logs.

use qf_protocol::{Command, Order, SpaceOrder};

use crate::command::{Action, Draft, unknown};
use crate::upkeep::plain;

fn space(order: SpaceOrder) -> Action {
    plain(Order::Space(order))
}

/// What belongs to the space of this server.
pub fn storage(words: &[&str]) -> Action {
    match words {
        ["list"] => Action::Ask(Command::Spaces),
        ["set", folder] => plain(Order::SetStorage {
            folder: (*folder).to_owned(),
        }),
        ["take", what] => space(SpaceOrder::TakeSpace {
            what: (*what).to_owned(),
        }),
        ["return", what] => space(SpaceOrder::ReturnSpace {
            what: (*what).to_owned(),
        }),
        _ => unknown(),
    }
}

/// Partitions.
pub fn partition(words: &[&str]) -> Action {
    match words {
        ["list"] => Action::Ask(Command::Spaces),
        ["create", name, "--size", size, rest @ ..] => create(name, size, rest),
        ["grow", name, "--size", size] => space(SpaceOrder::GrowPartition {
            name: (*name).to_owned(),
            size: (*size).to_owned(),
        }),
        ["mirror", name] => space(SpaceOrder::MirrorPartition {
            name: (*name).to_owned(),
        }),
        ["repair", name] => space(SpaceOrder::RepairPartition {
            name: (*name).to_owned(),
        }),
        ["delete", name] => space(SpaceOrder::DeletePartition {
            name: (*name).to_owned(),
        }),
        ["use", partition, "--for", purpose] => space(SpaceOrder::UsePartition {
            purpose: (*purpose).to_owned(),
            partition: own_disk(partition),
        }),
        _ => unknown(),
    }
}

fn create(name: &str, size: &str, mut rest: &[&str]) -> Action {
    let (mut mirror, mut disks) = (false, Vec::new());
    loop {
        rest = match rest {
            [] => break,
            ["--mirror", rest @ ..] => {
                mirror = true;
                rest
            }
            ["--disk", disk, rest @ ..] => {
                disks.push((*disk).to_owned());
                rest
            }
            _ => return unknown(),
        };
    }
    space(SpaceOrder::CreatePartition {
        name: name.to_owned(),
        size: size.to_owned(),
        disks,
        mirror,
    })
}

/// Volumes of Cubes.
pub fn volume(words: &[&str]) -> Action {
    match words {
        ["list"] => Action::Ask(Command::Volumes),
        ["delete", cube, volume] => Action::Change(Draft::DeleteVolume {
            cube: (*cube).to_owned(),
            volume: (*volume).to_owned(),
        }),
        ["move", cube, volume, "--to", partition] => space(SpaceOrder::MoveVolume {
            cube: (*cube).to_owned(),
            volume: (*volume).to_owned(),
            partition: own_disk(partition),
        }),
        _ => unknown(),
    }
}

/// The disk of the server itself has no name.
fn own_disk(partition: &str) -> String {
    let own = partition == "--server";
    (if own { "" } else { partition }).to_owned()
}
