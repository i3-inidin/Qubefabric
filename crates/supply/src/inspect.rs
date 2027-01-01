//! Looks at a complete image before the operator accepts it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use qf_crypto::{SigningKey, digest};
use qf_types::{Digest, ErrorCode, Failure, OrFail};

use crate::acceptance::{Acceptance, Weaknesses};
use crate::components::{Collector, Contents};
use crate::found::{Found, store};
use crate::image::{Defaults, Image};
use crate::layout::Layout;
use crate::trust::Approval;

/// An image of which every byte has been read and checked.
#[derive(Debug)]
pub struct Inspected {
    images: PathBuf,
    digest: Digest,
    claims: BTreeMap<String, String>,
    contents: Contents,
    defaults: Defaults,
    layout: Layout,
    size: u64,
}

/// Reads the only image in a folder completely.
///
/// # Errors
///
/// Fails if the image is damaged, incomplete or ambiguous.
pub fn inspect(images: &Path) -> Result<Inspected, Failure> {
    let image = Image::only(images)?;
    let mut collector = Collector::default();
    for layer in image.layers() {
        collector.add(layer?)?;
    }
    Ok(Inspected {
        images: images.to_owned(),
        digest: *image.digest(),
        claims: image.claims().clone(),
        contents: collector.contents(),
        defaults: image.defaults().clone(),
        layout: collector.layout,
        size: image.parts().filter_map(|(_, size)| size).sum(),
    })
}

/// Reads which packages an accepted image consists of.
///
/// # Errors
///
/// Fails if the image is damaged or incomplete.
pub fn contents(images: &Path, approval: &Approval) -> Result<Contents, Failure> {
    let mut collector = Collector::default();
    for layer in Image::open(images, approval)?.layers() {
        collector.add(layer?)?;
    }
    Ok(collector.contents())
}

impl Inspected {
    /// What is known about its content.
    #[must_use]
    pub const fn contents(&self) -> &Contents {
        &self.contents
    }

    /// Prepares what the operator is about to sign.
    ///
    /// # Errors
    ///
    /// Fails if the source is missing or not a simple text.
    pub fn accept(&self, source: &str, weaknesses: Weaknesses) -> Result<Acceptance, Failure> {
        let list = self.contents.to_list(&self.digest)?;
        let system = self.contents.system.as_ref();
        let document = Acceptance {
            version: 1,
            image: self.digest.to_string(),
            source: source.to_owned(),
            claims: self.claims.clone(),
            components: digest(&list).to_string(),
            packages: self.contents.components.len(),
            system: system.map(|system| system.name.clone()),
            weaknesses,
        };
        document.check()?;
        Ok(document)
    }

    /// Signs the acceptance and stores it with the component list next to the
    /// image.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be stored.
    pub fn sign(&self, acceptance: Acceptance, key: &SigningKey) -> Result<Approval, Failure> {
        let list = self.contents.to_list(&self.digest)?;
        store(&self.images, &self.digest, acceptance, &list, key)
    }

    /// Everything about the image, for somebody who decides later.
    ///
    /// # Errors
    ///
    /// Fails like [`accept`](Self::accept).
    pub fn found(&self, source: &str, weaknesses: Weaknesses) -> Result<Found, Failure> {
        let list = String::from_utf8(self.contents.to_list(&self.digest)?);
        Ok(Found {
            acceptance: self.accept(source, weaknesses)?,
            list: list.or_fail(ErrorCode::Invalid, "list of packages")?,
            command: self.defaults.command.clone(),
            user: self.defaults.user.clone(),
            folders: self.defaults.folders.clone(),
            ports: self.defaults.ports.clone(),
            entrypoint: self.defaults.entrypoint,
            hints: Some(self.layout.hints(source, &self.defaults)),
            size: self.size,
        })
    }
}
