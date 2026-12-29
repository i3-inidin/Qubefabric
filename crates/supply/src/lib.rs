//! Opens container images that a trusted key has signed, and proves that their
//! content matches the signed digest.
//!
//! An image is a folder in the OCI image layout. The caller names the digest of
//! the image manifest. Everything else is found through it, and every byte is
//! compared with the checksum that led to it.
//!
//! The way to an image always leads through [`Trust::approve`]. Without its
//! [`Approval`], [`Image::open`] cannot even be called.
//!
//! **Not covered yet:** proof of origin, component lists and the check for
//! known weaknesses.

mod checked;
mod document;
mod image;
mod trust;

pub use checked::LayerReader;
pub use image::{Defaults, Image};
pub use trust::{Approval, Trust, sign};
