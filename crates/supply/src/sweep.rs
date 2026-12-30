//! Removes images from the stock that nobody needs any more.

use std::collections::BTreeSet;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use qf_types::{Digest, ErrorCode, Failure, OrFail};

use crate::image::Image;

const WHAT: &str = "cannot remove old images";

/// Removes everything from the stock that does not belong to one of these
/// images. Nobody may add to the stock in the meantime.
///
/// # Errors
///
/// Fails if one of them cannot be read: then nobody knows what belongs to it,
/// and nothing is removed.
pub fn sweep(stock: &Path, needed: &[Digest]) -> Result<(), Failure> {
    let mut parts = BTreeSet::new();
    let mut images = BTreeSet::new();
    for digest in needed {
        images.insert(digest.hex());
        // An image may be missing if its first start has failed.
        if stock.join("blobs/sha256").join(digest.hex()).exists() {
            let image = Image::read(stock, digest)?;
            parts.extend(image.parts().map(|(digest, _)| digest.hex()));
        }
    }
    clear(&stock.join("blobs/sha256"), &parts)?;
    clear(&stock.join("qubefabric-signatures"), &images)
}

fn clear(folder: &Path, keep: &BTreeSet<String>) -> Result<(), Failure> {
    let entries = match fs::read_dir(folder) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        entries => entries.or_fail(ErrorCode::Unavailable, WHAT)?,
    };
    for entry in entries {
        let entry = entry.or_fail(ErrorCode::Unavailable, WHAT)?;
        if keep.contains(&*entry.file_name().to_string_lossy()) {
            continue;
        }
        let kind = entry.file_type().or_fail(ErrorCode::Unavailable, WHAT)?;
        let removed = if kind.is_dir() {
            fs::remove_dir_all(entry.path())
        } else {
            fs::remove_file(entry.path())
        };
        removed.or_fail(ErrorCode::Unavailable, WHAT)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_named_stays() {
        let folder = std::env::temp_dir().join(format!("qf-sweep-{}", std::process::id()));
        for name in ["a", "b", "c"] {
            fs::create_dir_all(folder.join(name)).unwrap();
            fs::write(folder.join(name).join("file"), "x").unwrap();
        }
        fs::write(folder.join("d"), "x").unwrap();
        clear(&folder, &BTreeSet::from(["b".to_owned(), "d".to_owned()])).unwrap();
        let mut left: Vec<_> = fs::read_dir(&folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(left, ["b", "d"]);
        fs::remove_dir_all(&folder).unwrap();
        clear(&folder, &BTreeSet::new()).unwrap();
    }
}
