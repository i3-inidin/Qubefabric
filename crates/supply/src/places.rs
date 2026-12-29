//! Where the acceptance of an image is stored, next to the image.
//!
//! An image folder may come from elsewhere, complete with links that lead to
//! files of the operator. No link is ever followed here.

use std::fs::{self, File};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};

use qf_crypto::Fingerprint;
use qf_types::{Digest, ErrorCode, Failure, OrFail};

const WHAT: &str = "cannot store the acceptance";

/// The files that belong to one image and one signer.
pub(crate) struct Places {
    all: PathBuf,
    folder: PathBuf,
    pub(crate) components: PathBuf,
    pub(crate) document: PathBuf,
    pub(crate) signature: PathBuf,
}

impl Places {
    pub(crate) fn new(images: &Path, digest: &Digest, signer: &Fingerprint) -> Self {
        let all = images.join("qubefabric-signatures");
        let folder = all.join(digest.hex());
        Self {
            components: folder.join("components.cdx.json"),
            document: folder.join(format!("{signer}.json")),
            signature: folder.join(format!("{signer}.sig")),
            all,
            folder,
        }
    }

    /// Stores all three files. Earlier ones are replaced.
    pub(crate) fn store(
        &self,
        components: &[u8],
        document: &[u8],
        signature: &[u8],
    ) -> Result<(), Failure> {
        for folder in [&self.all, &self.folder] {
            match fs::create_dir(folder) {
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
                result => result.or_fail(ErrorCode::Unavailable, WHAT)?,
            }
            if !folder.symlink_metadata().is_ok_and(|data| data.is_dir()) {
                let text = format!("{WHAT}: {} is not a real folder", folder.display());
                return Err(Failure::new(ErrorCode::Denied, text));
            }
        }
        // The signature comes last: without it the rest means nothing.
        for (path, data) in [
            (&self.components, components),
            (&self.document, document),
            (&self.signature, signature),
        ] {
            replace(path, data).or_fail(ErrorCode::Unavailable, WHAT)?;
        }
        Ok(())
    }
}

/// Removing a link does not touch what it leads to. Creating the file fails if
/// something else has taken its place.
fn replace(path: &Path, data: &[u8]) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let mut file = File::create_new(path)?;
    file.write_all(data)?;
    file.sync_all()
}

/// Reads a small regular file. A pipe or device would block or never end.
pub(crate) fn read_small(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let data = path.symlink_metadata()?;
    if !data.is_file() || data.len() > limit {
        return Err(io::Error::other("this file is not usable"));
    }
    fs::read(path)
}
