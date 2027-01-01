//! Keeps the data of Cubes in encrypted volumes.
//!
//! A volume is one file on the disk of the server that contains an encrypted
//! file system (LUKS2, AES-256-XTS). Every volume has a random key of its own.
//! Next to the file lies this key, but only wrapped by the KMS: whoever has the
//! disk alone can read nothing.
//!
//! The open key exists in memory for the moment in which the volume is opened.
//! After that only the kernel has it, as long as the Cube runs.
//!
//! A volume belongs to one Cube and is open for one run at a time. Every run
//! starts only after the end of the one before is certain.
//!
//! **Limits:** the encryption keeps data secret. It does not reveal that somebody
//! has brought back an older state of the whole disk. How much of a volume is in
//! use can be seen from outside.
//!
//! **Not covered yet:** several copies on several servers.

mod copy;
mod disk;
mod grow;
mod owner;
mod store;
mod tools;

pub use copy::{Still, all_go_on, bring_back};
pub use disk::{Opened, close, close_all, expect_room, open_all};
pub use store::{Keys, Spec, Volume, allocated, delete, hold_keys, rewrap};
