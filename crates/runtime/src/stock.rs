//! The images this server keeps, so that Cubes can start again by themselves.

use std::fs::{DirBuilder, File};
use std::os::unix::fs::DirBuilderExt;
use std::path::Path;

use qf_supply::{Approval, Image, Trust, sweep};
use qf_types::{Digest, ErrorCode, Failure, OrFail};

use crate::cube::{Cube, STOCK};
use crate::manifest::Manifest;
use crate::update;

/// Keeps images from being removed until the result is dropped.
pub(crate) fn using() -> Result<File, Failure> {
    let file = lock_file()?;
    file.lock_shared()
        .or_fail(ErrorCode::Unavailable, "cannot lock the images")?;
    Ok(file)
}

/// Approves an image and keeps a copy of it.
pub(crate) fn keep(images: &Path, digest: &Digest, trust: &Trust) -> Result<Approval, Failure> {
    let approval = trust.approve(images, digest)?;
    let image = Image::open(images, &approval)?;
    if images != Path::new(STOCK) {
        image.keep(Path::new(STOCK), &approval)?;
    }
    Ok(approval)
}

/// Copies the image of a Cube into another folder, with its signature.
///
/// # Errors
///
/// Fails if nobody who is trusted has signed it, or if the disk does.
pub fn copy_image(manifest: &Manifest, trust: &Trust, to: &Path) -> Result<(), Failure> {
    let _using = using()?;
    let stock = Path::new(STOCK);
    let approval = trust.approve(stock, &manifest.image)?;
    Image::open(stock, &approval)?.keep(to, &approval)
}

/// Removes the images that no Cube needs, neither now nor for the way back to
/// its former version. A failure only costs space, the next attempt follows.
pub(crate) fn tidy() {
    let _ = try_to_tidy();
}

fn try_to_tidy() -> Result<(), Failure> {
    let lock = lock_file()?;
    if lock.try_lock().is_err() {
        return Ok(());
    }
    let mut manifests = update::manifests()?;
    for cube in Cube::all()? {
        for file in [cube.wanted_file(), cube.current_file(), cube.former_file()] {
            match std::fs::read(file) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                manifest => manifests.push(manifest.or_fail(ErrorCode::Unavailable, "manifest")?),
            }
        }
    }
    // One that cannot be read could name any image, so nothing is removed.
    let needed: Result<Vec<Digest>, Failure> = manifests
        .iter()
        .map(|manifest| Manifest::parse(manifest).map(|manifest| manifest.image))
        .collect();
    sweep(Path::new(STOCK), &needed?)
}

fn lock_file() -> Result<File, Failure> {
    let what = "cannot lock the images";
    let mut folder = DirBuilder::new();
    let created = folder.recursive(true).mode(0o700).create(STOCK);
    created.or_fail(ErrorCode::Unavailable, what)?;
    File::create(Path::new(STOCK).join(".lock")).or_fail(ErrorCode::Unavailable, what)
}
