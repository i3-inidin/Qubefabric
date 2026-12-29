//! Decides which images may be used: those an accepted key has signed.
//!
//! For an unchanged image from elsewhere, the signature documents that the
//! operator has accepted it. It does not prove who built it.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use qf_crypto::{Fingerprint, PublicKey, Purpose, SigningKey};
use qf_types::{Digest, ErrorCode, Failure, OrFail};

use crate::image::Image;

/// Proof that a trusted key has signed exactly this image. It can only be
/// obtained from [`Trust::approve`], and no image opens without it.
#[derive(Debug, Clone)]
pub struct Approval {
    digest: Digest,
    signer: Fingerprint,
}

impl Approval {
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
    /// `MissingProof` if there is none, `Denied` if one was damaged or made
    /// for another image.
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
            let Ok(signature) = read_signature(&signature_file(images, digest, &signer)) else {
                continue;
            };
            if key.verify(Purpose::ImageApproval, digest.as_bytes(), &signature) {
                return Ok(Approval {
                    digest: *digest,
                    signer,
                });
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

/// Checks the complete image and signs it. Returns what was signed.
///
/// # Errors
///
/// Fails if the image is damaged, incomplete or ambiguous. Nothing is signed
/// that could not be started afterwards.
pub fn sign(images: &Path, key: &SigningKey) -> Result<Approval, Failure> {
    let what = "cannot store the signature";
    let digest = Image::check(images)?;
    let signature = key.sign(Purpose::ImageApproval, digest.as_bytes())?;
    let signer = key.public()?.fingerprint();
    let file = signature_file(images, &digest, &signer);
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder).or_fail(ErrorCode::Unavailable, what)?;
    }
    fs::write(file, signature).or_fail(ErrorCode::Unavailable, what)?;
    Ok(Approval { digest, signer })
}

fn signature_file(images: &Path, digest: &Digest, signer: &Fingerprint) -> PathBuf {
    let folder = images.join("qubefabric-signatures").join(digest.hex());
    folder.join(format!("{signer}.sig"))
}

fn read_signature(path: &Path) -> io::Result<Vec<u8>> {
    // An ML-DSA-65 signature has 3309 bytes. Nothing larger is read.
    let data = path.symlink_metadata()?;
    if !data.is_file() || data.len() > 8192 {
        return Err(io::Error::other("this is no signature"));
    }
    fs::read(path)
}
