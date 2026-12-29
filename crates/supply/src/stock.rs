//! Keeps a copy of an approved image on the server. A Cube that has to start
//! again on its own cannot rely on a folder that somebody has moved away.
//!
//! The copy proves nothing by itself: signature and content are checked anew at
//! every start, exactly as for a folder from elsewhere.

use std::fs::{self, DirBuilder, File};
use std::io::{self, Read, sink};
use std::os::unix::fs::DirBuilderExt;
use std::path::Path;

use qf_types::{Digest, ErrorCode, Failure, OrFail};

use crate::checked::Checked;
use crate::image::{DOCUMENT_LIMIT, Image, open_blob};
use crate::places::{Places, read_small};
use crate::trust::{Approval, DOCUMENT_LIMIT as ACCEPTANCE_LIMIT};

const WHAT: &str = "cannot keep the image";

impl Image {
    /// Copies the image and its approval into the stock. Parts that are there
    /// already and undamaged are not copied again.
    ///
    /// # Errors
    ///
    /// Fails if a part does not match its checksum or cannot be stored.
    pub fn keep(&self, stock: &Path, approval: &Approval) -> Result<(), Failure> {
        let blobs = stock.join("blobs/sha256");
        let mut folder = DirBuilder::new();
        let created = folder.recursive(true).mode(0o700).create(&blobs);
        created.or_fail(ErrorCode::Unavailable, WHAT)?;
        for (digest, size) in self.parts() {
            let target = blobs.join(digest.hex());
            if File::open(&target).is_ok_and(|file| passes(file, digest, size)) {
                continue;
            }
            let source = open_blob(self.folder(), digest)?;
            // Another start may be bringing the same part at this moment.
            let draft = target.with_extension(std::process::id().to_string());
            let copied = copy(source, digest, size, &draft, &target);
            if copied.is_err() {
                let _ = fs::remove_file(&draft);
            }
            copied.or_fail(ErrorCode::Denied, WHAT)?;
        }
        let places = |folder| Places::new(folder, self.digest(), approval.signer());
        let (from, to) = (places(self.folder()), places(stock));
        let read = |path: &Path| read_small(path, ACCEPTANCE_LIMIT);
        let all = |places: &Places| -> io::Result<[Vec<u8>; 3]> {
            let Places {
                components,
                document,
                signature,
                ..
            } = places;
            Ok([read(components)?, read(document)?, read(signature)?])
        };
        let acceptance = all(&from).or_fail(ErrorCode::Unavailable, WHAT)?;
        if all(&to).is_ok_and(|stored| stored == acceptance) {
            return Ok(());
        }
        let [components, document, signature] = &acceptance;
        to.store(components, document, signature)
    }
}

/// Without a size, the part is a document.
fn checked<R: Read>(file: R, digest: &Digest, size: Option<u64>) -> Checked<R> {
    match size {
        Some(size) => Checked::exact(file, *digest, size),
        None => Checked::limited(file, *digest, DOCUMENT_LIMIT),
    }
}

fn passes(file: File, digest: &Digest, size: Option<u64>) -> bool {
    io::copy(&mut checked(file, digest, size), &mut sink()).is_ok()
}

fn copy(
    source: File,
    digest: &Digest,
    size: Option<u64>,
    draft: &Path,
    target: &Path,
) -> io::Result<()> {
    let mut file = File::create(draft)?;
    io::copy(&mut checked(source, digest, size), &mut file)?;
    file.sync_all()?;
    fs::rename(draft, target)
}
