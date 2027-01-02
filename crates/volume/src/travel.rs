//! Moves the data of a volume to another partition.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;

use qf_types::{ErrorCode, Failure, Id, OrFail};
use rustix::fs::{FallocateFlags, fallocate};

use crate::disk::MIB;
use crate::place::expect_room;
use crate::store::Volume;

const WHAT: &str = "cannot move the volume";

/// Copies the encrypted file, and only then uses the new one and deletes the former.
/// Needs no key. `told` hears how many bytes are done, and can end it.
///
/// # Errors
///
/// Fails if the volume is open, or if there is no room. Then everything is as before.
pub fn relocate(
    volume: &Volume,
    place: Option<Id>,
    told: &mut dyn FnMut(u64) -> Result<(), Failure>,
) -> Result<(), Failure> {
    let _held = volume.hold()?;
    // It may have been moved or deleted in the meantime.
    let present = Volume::find(&volume.cube, &volume.name)?;
    let present = present.filter(|present| present.id() == volume.id());
    let present = present.ok_or_else(|| {
        let text = format!("volume {} is not there any more", volume.name);
        Failure::new(ErrorCode::Stale, text)
    })?;
    if present.is_open() {
        let text = format!("volume {} is in use", volume.name);
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    if present.place() == place.as_ref() {
        let text = format!("volume {} is there already", volume.name);
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    let new = present.clone().at(place);
    let copied = copy(&present, &new, told).and_then(|()| new.save());
    if let Err(failure) = copied {
        new.discard_data();
        return Err(failure);
    }
    present.discard_data();
    Ok(())
}

fn copy(
    from: &Volume,
    to: &Volume,
    told: &mut dyn FnMut(u64) -> Result<(), Failure>,
) -> Result<(), Failure> {
    let mut source = from.data()?;
    let size = source.metadata().or_fail(ErrorCode::Unavailable, WHAT)?;
    to.create_data_folder()?;
    // Left over from an earlier attempt.
    let _ = fs::remove_file(to.file());
    expect_room(to.place(), size.len().div_ceil(MIB))?;
    let target = File::options()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(to.file());
    let mut target = target.or_fail(ErrorCode::Unavailable, WHAT)?;
    fallocate(&target, FallocateFlags::empty(), 0, size.len())
        .or_fail(ErrorCode::Exhausted, WHAT)?;
    let mut buffer = vec![0; 4 * 1024 * 1024];
    let mut done = 0;
    loop {
        let count = source.read(&mut buffer);
        let count = count.or_fail(ErrorCode::Unavailable, WHAT)?;
        let Some(part) = buffer.get(..count).filter(|part| !part.is_empty()) else {
            break;
        };
        let written = target.write_all(part);
        written.or_fail(ErrorCode::Unavailable, WHAT)?;
        done += count as u64;
        told(done)?;
    }
    target.sync_all().or_fail(ErrorCode::Unavailable, WHAT)?;
    if done != size.len() {
        let text = "the copy is not complete";
        return Err(Failure::new(ErrorCode::UnknownOutcome, text));
    }
    Ok(())
}
