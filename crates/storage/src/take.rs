//! Gives Qubefabric a part of a disk, and gives it back.

use qf_types::{ErrorCode, Failure};

use crate::device::{Device, LEAST, Piece, State, devices, is_claimed};
use crate::group::{GROUP, Group};
use crate::table::{cut, uncut};
use crate::tools::{lock, missing, run, settle};

const GIB: u64 = 1024 * 1024 * 1024;

/// What a person has chosen.
enum Target {
    /// A whole disk, with the partitions that go away.
    Whole(Device, Vec<String>),
    /// A partition, or something else that is there already.
    Present(Piece),
    /// A part without a partition.
    Free(Device, Piece),
}

impl Target {
    fn find(what: &str) -> Result<Self, Failure> {
        let in_use = || {
            let text = format!("{what} is in use and cannot be taken");
            Err(Failure::new(ErrorCode::Conflict, text))
        };
        for disk in devices()? {
            let piece = disk.pieces.iter().find(|piece| piece.name == what).cloned();
            if disk.path == what && (disk.whole || piece.is_none()) {
                if !disk.whole {
                    return in_use();
                }
                let parts = disk
                    .pieces
                    .iter()
                    .filter(|piece| piece.state == State::Idle);
                let parts = parts.map(|piece| piece.name.clone());
                let parts = parts.filter(|name| *name != disk.path).collect();
                return Ok(Self::Whole(disk, parts));
            }
            match piece {
                None => {}
                Some(piece) if piece.state == State::Free => return Ok(Self::Free(disk, piece)),
                Some(piece) if piece.state == State::Idle && piece.bytes >= LEAST => {
                    return Ok(Self::Present(piece));
                }
                Some(piece) if piece.state == State::Ours => {
                    let text = format!("{what} belongs to the space for partitions already");
                    return Err(Failure::new(ErrorCode::Conflict, text));
                }
                Some(piece) if piece.state == State::Idle => {
                    let text = format!("{what} has less than 1 GiB");
                    return Err(Failure::new(ErrorCode::Invalid, text));
                }
                Some(_) => return in_use(),
            }
        }
        let text = format!("there is no {what} on this server, or no longer");
        Err(Failure::new(ErrorCode::Invalid, text))
    }
}

/// Says what taking it means.
///
/// # Errors
///
/// Fails if it is in use or does not exist.
pub fn preview_take(what: &str) -> Result<String, Failure> {
    let target = Target::find(what)?;
    let held = |pieces: &[Piece]| {
        let held = pieces.iter().filter(|piece| !piece.holds.is_empty());
        let held: Vec<String> = held
            .map(|piece| format!("{} with {}", piece.name, piece.holds))
            .collect();
        if held.is_empty() {
            "nothing is stored there as far as the system can tell".to_owned()
        } else {
            format!("EVERYTHING ON IT: {}", held.join(", "))
        }
    };
    let (taken, lost) = match &target {
        Target::Whole(disk, _) => (
            format!(
                "the whole disk {} {}, {} GiB",
                disk.path,
                disk.model,
                disk.bytes / GIB
            ),
            held(&disk.pieces),
        ),
        Target::Present(piece) => (
            format!("partition {}, {} GiB", piece.name, piece.bytes / GIB),
            held(std::slice::from_ref(piece)),
        ),
        Target::Free(disk, piece) => (
            format!(
                "the free part of disk {} {}, {} GiB",
                disk.path,
                disk.model,
                piece.bytes / GIB
            ),
            "nothing. The partitions of this disk stay as they are and go on working".to_owned(),
        ),
    };
    let mut text = format!(
        "Take      {taken}\n\
         Lost      {lost}\n\
         Effect    it belongs to the space for partitions from now on. What they are used for\n\
         \u{20}         is decided afterwards"
    );
    let packages = missing();
    if !packages.is_empty() {
        text = format!(
            "{text}\nInstall   the packages {} first",
            packages.join(" and ")
        );
    }
    Ok(text)
}

/// Takes it. The packages in [`missing`] must be there.
///
/// # Errors
///
/// Fails if somebody has begun to use it.
pub fn take(what: &str) -> Result<String, Failure> {
    let _lock = lock()?;
    let path = match Target::find(what)? {
        Target::Free(disk, piece) => cut(&disk, piece.start, piece.bytes)?,
        Target::Present(piece) => {
            clear(&piece.name)?;
            piece.name
        }
        Target::Whole(disk, parts) => {
            for part in &parts {
                clear(part)?;
            }
            clear(&disk.path)?;
            if !parts.is_empty() || disk.table.is_some() {
                run("blockdev", &["--rereadpt", &disk.path])?;
                settle();
            }
            disk.path
        }
    };
    run("pvcreate", &["--yes", &path])?;
    if Group::read()?.is_some() {
        run("vgextend", &[GROUP, &path])?;
    } else {
        run("vgcreate", &[GROUP, &path])?;
    }
    Ok(format!("{path} belongs to the space for partitions now"))
}

/// Removes what tells programs that something is stored here.
fn clear(path: &str) -> Result<(), Failure> {
    if is_claimed(path) {
        let text = format!("{path} is in use");
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    run("wipefs", &["--all", path]).map(|_| ())
}

/// The piece, if nothing lies on it.
fn unused(path: &str) -> Result<Group, Failure> {
    let group = Group::expect()?;
    let Some(piece) = group.pieces.iter().find(|piece| piece.path == path) else {
        let text = format!("{path} does not belong to the space for partitions");
        return Err(Failure::new(ErrorCode::Invalid, text));
    };
    if piece.free < piece.bytes {
        let on = group.partitions.iter();
        let on = on.filter(|one| one.pieces.iter().any(|other| other == path));
        let on: Vec<&str> = on.map(|one| one.name.as_str()).collect();
        let text = format!("these partitions lie on {path}: {}", on.join(", "));
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    Ok(group)
}

/// Says what giving it back means.
///
/// # Errors
///
/// Fails if a partition lies on it.
pub fn preview_give_back(path: &str) -> Result<String, Failure> {
    unused(path)?;
    Ok(format!(
        "Give back {path}\n\
         Effect    it does not belong to the space for partitions any more. If Qubefabric has\n\
         \u{20}         made it of a free part of the disk, that part is free again"
    ))
}

/// Gives it back.
///
/// # Errors
///
/// Fails if a partition lies on it.
pub fn give_back(path: &str) -> Result<String, Failure> {
    let _lock = lock()?;
    let group = unused(path)?;
    let disk = devices()?
        .into_iter()
        .find(|disk| disk.pieces.iter().any(|piece| piece.name == path));
    if group.pieces.len() == 1 && group.missing == 0 {
        run("vgremove", &["--yes", GROUP])?;
    } else {
        run("vgreduce", &[GROUP, path])?;
    }
    run("pvremove", &["--yes", path])?;
    if let Some(disk) = disk.filter(|disk| disk.path != path && disk.table.is_some()) {
        uncut(&disk.path, path)?;
    }
    Ok(format!("{path} was given back"))
}
