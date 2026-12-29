//! Decides which images may be used: those an accepted key has signed.
//!
//! For an unchanged image from elsewhere, the signature documents that the
//! operator has accepted it. It does not prove who built it.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use qf_crypto::{Fingerprint, PublicKey, Purpose, digest as checksum};
use qf_types::{Digest, ErrorCode, Failure};

use crate::acceptance::Acceptance;

/// An ML-DSA-65 signature has 3309 bytes.
const SIGNATURE_LIMIT: u64 = 8192;
const DOCUMENT_LIMIT: u64 = 16 * 1024 * 1024;

/// Proof that a trusted key has signed exactly this image. It can only be
/// obtained from [`Trust::approve`], and no image opens without it.
#[derive(Debug, Clone)]
pub struct Approval {
    digest: Digest,
    signer: Fingerprint,
    acceptance: Acceptance,
}

impl Approval {
    pub(crate) const fn new(digest: Digest, signer: Fingerprint, acceptance: Acceptance) -> Self {
        Self {
            digest,
            signer,
            acceptance,
        }
    }

    /// What was known when it was accepted.
    #[must_use]
    pub const fn acceptance(&self) -> &Acceptance {
        &self.acceptance
    }

    /// The approved image.
    #[must_use]
    pub const fn digest(&self) -> &Digest {
        &self.digest
    }

    /// The key that signed it.
    #[must_use]
    pub const fn signer(&self) -> &Fingerprint {
        &self.signer
    }
}

/// The keys this server accepts.
#[derive(Debug, Clone)]
pub struct Trust(Vec<PublicKey>);

impl Trust {
    /// Accepts images signed by one of these keys.
    #[must_use]
    pub const fn new(keys: Vec<PublicKey>) -> Self {
        Self(keys)
    }

    /// All accepted keys.
    #[must_use]
    pub fn keys(&self) -> &[PublicKey] {
        &self.0
    }

    /// Looks for a valid signature of a trusted key.
    ///
    /// # Errors
    ///
    /// `MissingProof` if there is none or its component list is missing,
    /// `Denied` if one was damaged or made for another image.
    pub fn approve(&self, images: &Path, digest: &Digest) -> Result<Approval, Failure> {
        if self.0.is_empty() {
            return Err(Failure::new(
                ErrorCode::MissingProof,
                "no key for images is trusted on this server, see: qf image trust",
            ));
        }
        let mut damaged = false;
        for key in &self.0 {
            let signer = key.fingerprint();
            let places = Places::new(images, digest, &signer);
            let (Ok(signature), Ok(document)) = (
                read_small(&places.signature, SIGNATURE_LIMIT),
                read_small(&places.document, DOCUMENT_LIMIT),
            ) else {
                continue;
            };
            if key.verify(Purpose::ImageApproval, &document, &signature) {
                let acceptance = Acceptance::read(&document, digest)?;
                let list = read_small(&places.components, DOCUMENT_LIMIT);
                if !list.is_ok_and(|list| checksum(&list).to_string() == acceptance.components) {
                    let text = "the component list of the image is missing or was changed";
                    return Err(Failure::new(ErrorCode::MissingProof, text));
                }
                return Ok(Approval::new(*digest, signer, acceptance));
            }
            damaged = true;
        }
        Err(if damaged {
            let text = format!("the signature of image {digest} is not valid");
            Failure::new(ErrorCode::Denied, text)
        } else {
            let text = format!("image {digest} is not signed by a trusted key");
            Failure::new(ErrorCode::MissingProof, text)
        })
    }
}

/// Where the acceptance of an image is stored, next to the image.
pub(crate) struct Places {
    pub(crate) folder: PathBuf,
    pub(crate) components: PathBuf,
    pub(crate) document: PathBuf,
    pub(crate) signature: PathBuf,
}

impl Places {
    pub(crate) fn new(images: &Path, digest: &Digest, signer: &Fingerprint) -> Self {
        let folder = images.join("qubefabric-signatures").join(digest.hex());
        Self {
            components: folder.join("components.cdx.json"),
            document: folder.join(format!("{signer}.json")),
            signature: folder.join(format!("{signer}.sig")),
            folder,
        }
    }
}

fn read_small(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    // Only regular files: a pipe or device would block or never end.
    let data = path.symlink_metadata()?;
    if !data.is_file() || data.len() > limit {
        return Err(io::Error::other("this file is not usable"));
    }
    fs::read(path)
}
