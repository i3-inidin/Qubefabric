//! Orders about disks, partitions and where volumes lie.

use serde::{Deserialize, Serialize};

/// What happens with the space of this server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "order",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum SpaceOrder {
    /// Gives Qubefabric a free part of a disk, a partition or a whole disk.
    TakeSpace {
        /// Its name, as the list of disks shows it.
        what: String,
    },
    /// Takes it away again.
    ReturnSpace {
        /// The device.
        what: String,
    },
    /// Creates a partition.
    CreatePartition {
        /// Its name.
        name: String,
        /// Its size in MiB.
        size: String,
        /// Names of disks. Empty: wherever there is room.
        disks: Vec<String>,
        /// Whether everything is kept on two disks.
        mirror: bool,
    },
    /// Enlarges one.
    GrowPartition {
        /// Its name.
        name: String,
        /// Its new size in MiB.
        size: String,
    },
    /// Keeps everything on a second disk as well.
    MirrorPartition {
        /// Its name.
        name: String,
    },
    /// Makes the lost side of a mirror anew.
    RepairPartition {
        /// Its name.
        name: String,
    },
    /// Deletes one with its content.
    DeletePartition {
        /// Its name.
        name: String,
    },
    /// Decides what a partition is used for.
    UsePartition {
        /// `cubes`, `machines` or `backups`.
        purpose: String,
        /// Its name. Empty: the disk of the server itself.
        partition: String,
    },
    /// Takes the data of a volume to another partition.
    MoveVolume {
        /// Name of the Cube.
        cube: String,
        /// Name of the volume.
        volume: String,
        /// Name of the partition. Empty: the disk of the server itself.
        partition: String,
    },
}
