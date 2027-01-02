//! Orders about disks, partitions and where volumes lie.

use qf_access::Action;
use qf_protocol::SpaceOrder;
use qf_types::{ErrorCode, Failure};

use crate::orders::{Checked, name};

impl<'a> Checked<'a> {
    /// Reads one.
    pub(crate) fn of_space(order: &'a SpaceOrder) -> Result<Self, Failure> {
        let disks = |action, words| Ok(Self::plain(action, "disks", words));
        match order {
            SpaceOrder::TakeSpace { what } => disks(Action::TakeSpace, vec!["space-take", what]),
            SpaceOrder::ReturnSpace { what } => {
                disks(Action::ReturnSpace, vec!["space-return", what])
            }
            SpaceOrder::CreatePartition {
                name: new,
                size,
                disks: on,
                mirror,
            } => {
                let how = if *mirror { "mirror" } else { "once" };
                let mut words = vec!["partition-add", name(new)?, size, how];
                for disk in on {
                    plain(disk)?;
                    words.push(disk);
                }
                disks(Action::CreatePartition, words)
            }
            SpaceOrder::GrowPartition { name: one, size } => disks(
                Action::GrowPartition,
                vec!["partition-grow", name(one)?, size],
            ),
            SpaceOrder::MirrorPartition { name: one } => {
                disks(Action::GrowPartition, vec!["partition-mirror", name(one)?])
            }
            SpaceOrder::RepairPartition { name: one } => {
                disks(Action::GrowPartition, vec!["partition-repair", name(one)?])
            }
            SpaceOrder::DeletePartition { name: one } => disks(
                Action::DeletePartition,
                vec!["partition-delete", name(one)?],
            ),
            SpaceOrder::UsePartition { purpose, partition } => disks(
                Action::UsePartition,
                vec!["partition-use", name(purpose)?, either(partition)?],
            ),
            SpaceOrder::MoveVolume {
                cube,
                volume,
                partition,
            } => {
                let words = vec![
                    "volume-move",
                    name(cube)?,
                    name(volume)?,
                    either(partition)?,
                ];
                Ok(Self::plain(Action::MoveVolume, cube, words))
            }
        }
    }
}

/// The name of a partition, or nothing for the disk of the server itself.
fn either(partition: &str) -> Result<&str, Failure> {
    if partition.is_empty() {
        return Ok(partition);
    }
    name(partition)
}

/// A disk is called like `sda` or `sda+sdb`.
fn plain(disk: &str) -> Result<(), Failure> {
    let allowed = |byte: u8| byte.is_ascii_alphanumeric() || b"+-_".contains(&byte);
    if !disk.is_empty() && !disk.starts_with('-') && disk.bytes().all(allowed) {
        return Ok(());
    }
    let text = format!("{disk:?} is no name of a disk");
    Err(Failure::new(ErrorCode::Invalid, text))
}
