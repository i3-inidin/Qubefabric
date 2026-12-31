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
//! Before the operator signs, [`inspect`] lists the packages in the image. What
//! is signed is an [`Acceptance`]: image, stated source, component list and
//! known weaknesses.
//!
//! **Not covered yet:** proof of origin by the maker of an image, and looking for
//! new weaknesses of images that are already in use (after the prototype).

mod acceptance;
mod checked;
mod components;
mod document;
mod found;
mod hints;
mod image;
mod inspect;
mod layout;
mod places;
mod reference;
mod stock;
mod sweep;
mod trust;

pub use acceptance::{Acceptance, Weakness, Weaknesses};
pub use checked::LayerReader;
pub use components::{Component, Contents, System};
pub use found::Found;
pub use hints::Hints;
pub use image::{Defaults, Image};
pub use inspect::{Inspected, inspect};
pub use reference::Reference;
pub use sweep::sweep;
pub use trust::{Approval, Trust};
