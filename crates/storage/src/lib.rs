//! Disks, free space and partitions of this server.
//!
//! A person gives Qubefabric some space: a part of a disk that nobody uses, a
//! partition or a whole disk. All of it together is the space for partitions. Each
//! partition gets a name and a size, can lie on two disks at once, and can grow.
//! What it is used for is decided elsewhere.
//!
//! - **Nothing is taken by itself.** A disk that is connected stays as it is until
//!   somebody orders otherwise.
//! - **What is in use is never touched.** The kernel is asked as well, just before.
//! - **The disks themselves know what is on them.** After the system was installed
//!   anew, the partitions are there again.
//!
//! The kernel does the work, with the logical volumes of LVM. Everything lies in
//! one volume group, [`GROUP`].

mod device;
mod group;
mod partition;
mod place;
mod table;
mod take;
mod tools;

pub use device::{Device, Piece, State, devices, disks_below};
pub use group::{GROUP, Group, Partition, Stock};
pub use partition::{
    Wanted, create, delete, grow, mirror, preview_create, preview_delete, preview_grow,
    preview_mirror, preview_repair, repair,
};
pub use place::{BASE, Purpose, check, is_there, leave, open_all, partition_of, point, usual};
pub use place::{expect, opened, remember, unopened};
pub use take::{give_back, preview_give_back, preview_take, take};
pub use tools::missing;
