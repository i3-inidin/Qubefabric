//! Keeps copies of volumes and settings in a folder on another disk.
//!
//! ```text
//! <folder>/qubefabric/<server>/
//!   images/            the images of the Cubes, with their signatures
//!   blocks/            parts of volumes, each one named by its checksum
//!   backups/<time>/    what belongs to one backup
//! ```
//!
//! A volume is cut into blocks of 4 MiB. A block that is there already is not
//! stored again. So every backup is complete by itself, but only takes the room
//! for what has changed.
//!
//! A single Cube that is taken elsewhere has the same form in a folder of its own.
//!
//! **What others can read:** volumes stay encrypted, their keys are wrapped by the
//! KMS. Secrets and private keys of websites are encrypted in the same way. The
//! settings of Cubes, their images and names can be read by whoever has the folder.
//!
//! **What others can change:** every block and image is checked when it is used.
//! The settings are bound to the encrypted part. Without a KMS there is none, and
//! nothing would show that somebody has changed them.

mod blocks;
mod holder;
mod kept;
mod place;
mod sheet;

pub use blocks::{Blocks, Map};
pub use holder::Holder;
pub use kept::Kept;
pub use place::{About, Name, Place, Seal};
pub use sheet::{CubeCopy, Pair, Private, Sheet, VolumeCopy};
