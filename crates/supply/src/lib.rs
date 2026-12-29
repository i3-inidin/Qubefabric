//! Opens container images and proves that their content matches the digest.
//!
//! An image is a folder in the OCI image layout. The caller names the digest of
//! the image manifest. Everything else is found through it, and every byte is
//! compared with the checksum that led to it.
//!
//! **Not covered yet:** signatures, provenance and component lists. A matching
//! digest says that the content is the named one, not who built it.

mod checked;
mod document;
mod image;

pub use checked::LayerReader;
pub use image::{Defaults, Image};
