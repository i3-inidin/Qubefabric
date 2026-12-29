//! Decides which images may be used: those an accepted key has signed.
//!
//! For an unchanged image from elsewhere, the signature documents that the
//! operator has accepted it. It does not prove who built it.

use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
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

/// The keys this server accepts, one file per key.
#[derive(Debug, Clone)]
pub struct Trust {
    folder: PathBuf,
}

impl Trust {
    /// Uses the keys in this folder. It does not have to exist.
    #[must_use]
    pub fn new(folder: PathBuf) -> Self {
        Self { folder }
    }

    /// Accepts images signed by this key from now on.
    ///
    /// # Errors
    ///
    /// Fails if the key cannot be stored.
    pub fn add(&self, key: &PublicKey) -> Result<Fingerprint, Failure> {
        let what = "cannot store the key";
        let name = key.fingerprint();
        let pem = key.to_pem()?;
        let write = || -> io::Result<()> {
            let mut builder = DirBuilder::new();
            builder.recursive(true).mode(0o755).create(&self.folder)?;
            let draft = self.folder.join("new");
            let mut file = OpenOptions::new()
                .create(true)
                .truncate(true)
                .write(true)
                .mode(0o644)
                .open(&draft)?;
            file.write_all(&pem)?;
            file.sync_all()?;
            fs::rename(draft, self.file(&name))
        };
        write().or_fail(ErrorCode::Unavailable, what)?;
        Ok(name)
    }

    /// No longer accepts images signed by this key. Running Cubes continue.
    ///
    /// # Errors
    ///
    /// Fails if the key is not trusted or cannot be removed.
    pub fn remove(&self, name: &Fingerprint) -> Result<(), Failure> {
        match fs::remove_file(self.file(name)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Err(Failure::new(
                ErrorCode::Invalid,
                format!("the key {name} is not trusted here"),
            )),
            result => result.or_fail(ErrorCode::Unavailable, "cannot remove the key"),
        }
    }

    /// All accepted keys.
    ///
    /// # Errors
    ///
    /// Fails if a key is damaged or if somebody other than the owner of the
    /// folder could have changed it. A doubtful list is not used at all.
    pub fn keys(&self) -> Result<Vec<PublicKey>, Failure> {
        let what = "cannot read the trusted keys";
        let entries = match fs::read_dir(&self.folder) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            entries => entries.or_fail(ErrorCode::Unavailable, what)?,
        };
        let owner = protected(&self.folder, None)?;
        let mut keys = Vec::new();
        for entry in entries {
            let path = entry.or_fail(ErrorCode::Unavailable, what)?.path();
            if path.extension().is_none_or(|extension| extension != "pem") {
                continue;
            }
            protected(&path, Some(owner))?;
            let pem = fs::read(&path).or_fail(ErrorCode::Unavailable, what)?;
            let key = PublicKey::from_pem(&pem)?;
            if self.file(&key.fingerprint()) != path {
                let text = format!("the trusted key {} has a wrong name", path.display());
                return Err(Failure::new(ErrorCode::Denied, text));
            }
            keys.push(key);
        }
        Ok(keys)
    }

    /// Looks for a valid signature of a trusted key.
    ///
    /// # Errors
    ///
    /// `MissingProof` if there is none, `Denied` if one was damaged or made
    /// for another image.
    pub fn approve(&self, images: &Path, digest: &Digest) -> Result<Approval, Failure> {
        let keys = self.keys()?;
        if keys.is_empty() {
            return Err(Failure::new(
                ErrorCode::MissingProof,
                "no key for images is trusted on this server, see: qf image trust",
            ));
        }
        let mut damaged = false;
        for key in keys {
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

    fn file(&self, name: &Fingerprint) -> PathBuf {
        self.folder.join(format!("{name}.pem"))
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

/// Makes sure that only the owner can write. Returns the owner.
fn protected(path: &Path, owner: Option<u32>) -> Result<u32, Failure> {
    let data = path
        .symlink_metadata()
        .or_fail(ErrorCode::Unavailable, "cannot read the trusted keys")?;
    let foreign = owner.is_some_and(|owner| owner != data.uid());
    if foreign || data.is_symlink() || data.mode() & 0o022 != 0 {
        let text = format!("others could have changed {}", path.display());
        return Err(Failure::new(ErrorCode::Denied, text));
    }
    Ok(data.uid())
}
