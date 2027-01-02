//! Gives a volume more room. Its data stays, and it never gets smaller: what lies
//! in the part that would go cannot be known.

use std::fs::File;

use qf_types::{ErrorCode, Failure, OrFail};
use rustix::fs::{FallocateFlags, fallocate};

use crate::disk::MIB;
use crate::place::expect_room;
use crate::store::Volume;
use crate::tools::{Tool, run};

/// Extends the file of a closed volume. Its note still names the former size, so
/// the next start does this again if something goes wrong in between.
pub(crate) fn extend(volume: &Volume, size_mib: u64) -> Result<(), Failure> {
    let what = format!("volume {} cannot grow to {size_mib} MiB", volume.name);
    let file = File::options().write(true).open(volume.file());
    let file = file.or_fail(ErrorCode::Unavailable, &what)?;
    let present = file.metadata().or_fail(ErrorCode::Unavailable, &what)?;
    let wanted = size_mib * MIB;
    if present.len() >= wanted {
        return Ok(());
    }
    let more = (wanted - present.len()).div_ceil(MIB);
    expect_room(volume.place(), more)?;
    fallocate(&file, FallocateFlags::empty(), 0, wanted).or_fail(ErrorCode::Exhausted, &what)?;
    file.sync_all().or_fail(ErrorCode::Unavailable, &what)
}

/// Lets the file system in an open volume use all of it, and notes the new size.
pub(crate) fn fill_up(volume: &mut Volume, size_mib: u64) -> Result<(), Failure> {
    run(Tool::Resize.command()?.arg(volume.device()), &[])?;
    volume.note.size_mib = size_mib;
    volume.save()
}
