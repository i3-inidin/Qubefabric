//! Divides the space: creates, enlarges, mirrors, repairs and deletes partitions.

use qf_types::{ErrorCode, Failure, Id};

use crate::device::disk_of;
use crate::group::{EXTENT, GROUP, Group, Partition, device, volume};
use crate::place::{close, open};
use crate::tools::{lock, run, settle};

const MIB: u64 = 1024 * 1024;
/// A file system needs some room for itself.
const SMALLEST_MIB: u64 = 128;

/// What a person wants.
#[derive(Debug, Clone)]
pub struct Wanted {
    /// Its name.
    pub name: Id,
    /// Its size in MiB.
    pub mib: u64,
    /// On which disks. Empty: wherever there is room.
    pub disks: Vec<String>,
    /// Whether all data is kept on two disks.
    pub mirror: bool,
}

fn refuse(text: impl Into<String>) -> Failure {
    Failure::new(ErrorCode::Invalid, text)
}

fn no_room(text: String) -> Failure {
    Failure::new(ErrorCode::Exhausted, text)
}

/// Full steps for a size in MiB.
fn steps(mib: u64) -> u64 {
    mib.saturating_mul(MIB)
        .div_ceil(EXTENT)
        .saturating_mul(EXTENT)
}

/// Chooses one device on each of `count` disks that has so much room.
fn on_disks(group: &Group, disks: &[String], count: usize, bytes: u64) -> Option<Vec<String>> {
    let mut best = Vec::new();
    for disk in disks {
        let pieces = group.pieces.iter().filter(|piece| piece.disk == *disk);
        best.extend(pieces.max_by_key(|piece| piece.free));
    }
    best.retain(|piece| piece.free >= bytes);
    best.sort_by_key(|piece| std::cmp::Reverse(piece.free));
    // A device that lies on both disks already would be no second one.
    let mut chosen: Vec<&crate::Stock> = Vec::new();
    for piece in best {
        let apart = |one: &&crate::Stock| {
            let mut names = one.disk.split('+');
            names.all(|name| !piece.disk.split('+').any(|other| other == name))
        };
        if chosen.iter().all(apart) {
            chosen.push(piece);
        }
    }
    let paths = chosen.iter().take(count).map(|piece| piece.path.clone());
    (chosen.len() >= count).then(|| paths.collect())
}

/// Chooses the devices for a new partition.
fn choose(group: &Group, wanted: &Wanted) -> Result<Vec<String>, Failure> {
    let name = &wanted.name;
    if group.partitions.iter().any(|one| one.name == *name) {
        let text = format!("there is a partition {name} already");
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    if wanted.mib < SMALLEST_MIB {
        let text = format!("a partition has at least {SMALLEST_MIB} MiB");
        return Err(refuse(text));
    }
    let all = group.disks();
    if let Some(unknown) = wanted.disks.iter().find(|disk| !all.contains(disk)) {
        let text = format!("there is no space on a disk {unknown}");
        return Err(refuse(text));
    }
    let disks = if wanted.disks.is_empty() {
        &all
    } else {
        &wanted.disks
    };
    let bytes = steps(wanted.mib);
    if wanted.mirror {
        // Each side also notes what it knows about the other one.
        return on_disks(group, disks, 2, bytes + EXTENT).ok_or_else(|| {
            no_room(format!(
                "no two disks have {} MiB in one piece each. Take space on a second disk \
                 first, or choose a smaller size",
                wanted.mib
            ))
        });
    }
    if let Some(one) = on_disks(group, disks, 1, bytes) {
        return Ok(one);
    }
    let pieces = group.pieces.iter();
    let pieces: Vec<_> = pieces.filter(|piece| disks.contains(&piece.disk)).collect();
    let free: u64 = pieces.iter().map(|piece| piece.free).sum();
    if free < bytes {
        let text = format!("only {} MiB are free there", free / MIB);
        return Err(no_room(text));
    }
    Ok(pieces.iter().map(|piece| piece.path.clone()).collect())
}

fn names(devices: &[String]) -> String {
    let mut disks: Vec<String> = devices.iter().map(|path| disk_of(path)).collect();
    disks.sort();
    disks.dedup();
    disks.join(" and ")
}

/// Says what creating one means.
///
/// # Errors
///
/// Fails if it is not possible.
pub fn preview_create(wanted: &Wanted) -> Result<String, Failure> {
    let devices = choose(&Group::expect()?, wanted)?;
    let safety = if wanted.mirror {
        "everything is written to both disks. If one fails, nothing is lost"
    } else {
        "the data is there once. If the disk fails, it is lost"
    };
    Ok(format!(
        "Create    partition {} with {} MiB\n\
         On        {}\n\
         Safety    {safety}\n\
         Effect    it is empty and can be used at once. It can grow later, and never shrinks\n\
         Note      volumes on it are encrypted. Backups and logs lie on it as they are",
        wanted.name,
        steps(wanted.mib) / MIB,
        names(&devices)
    ))
}

/// Creates one. It is open on return.
///
/// # Errors
///
/// Fails if there is no room. Nothing is left then.
pub fn create(wanted: &Wanted) -> Result<String, Failure> {
    let _lock = lock()?;
    let devices = choose(&Group::expect()?, wanted)?;
    let (name, size) = (volume(&wanted.name), format!("{}b", steps(wanted.mib)));
    let mut words = vec!["--yes", "--name", &name, "--size", &size];
    words.extend(["--wipesignatures", "y", "--zero", "y"]);
    if wanted.mirror {
        words.extend(["--type", "raid1", "--mirrors", "1"]);
    }
    words.push(GROUP);
    words.extend(devices.iter().map(String::as_str));
    run("lvcreate", &words)?;
    settle();
    let path = device(&wanted.name);
    let options = ["-q", "-m", "0", "-E", "nodiscard", "-L"];
    let label = wanted
        .name
        .as_str()
        .get(..16)
        .unwrap_or(wanted.name.as_str());
    let made = run("mkfs.ext4", &[&options[..], &[label, &path]].concat());
    let made = made.and_then(|_| open(Group::expect()?.partition(wanted.name.as_str())?));
    if let Err(failure) = made {
        let _ = run("lvremove", &["--yes", &format!("{GROUP}/{name}")]);
        return Err(failure);
    }
    Ok(format!("partition {} was created", wanted.name))
}

/// Where a partition can take more room from.
fn growth(group: &Group, one: &Partition, mib: u64) -> Result<Vec<String>, Failure> {
    let bytes = steps(mib);
    let more = bytes.saturating_sub(one.bytes);
    if more == 0 {
        let text = format!(
            "partition {} has {} MiB already, and partitions never get smaller",
            one.name,
            one.bytes / MIB
        );
        return Err(refuse(text));
    }
    let free = |path: &String| {
        let mut pieces = group.pieces.iter();
        pieces
            .find(|piece| piece.path == *path)
            .map_or(0, |piece| piece.free)
    };
    if one.mirrored {
        if one.pieces.len() >= 2 && one.pieces.iter().all(|path| free(path) >= more) {
            return Ok(one.pieces.clone());
        }
        let most = one.pieces.iter().map(free).min().unwrap_or(0);
        return Err(no_room(format!(
            "a mirrored partition grows on both of its disks. At most {} MiB are free there",
            most / MIB
        )));
    }
    if one.pieces.iter().map(free).sum::<u64>() >= more {
        return Ok(one.pieces.clone());
    }
    if group.free >= more {
        // Its own disks come first.
        let mut all = one.pieces.clone();
        let others = group.pieces.iter().map(|piece| &piece.path);
        all.extend(others.filter(|path| !one.pieces.contains(path)).cloned());
        return Ok(all);
    }
    let text = format!("only {} MiB are free", group.free / MIB);
    Err(no_room(text))
}

/// Says what enlarging one means.
///
/// # Errors
///
/// Fails if it is not possible.
pub fn preview_grow(name: &str, mib: u64) -> Result<String, Failure> {
    let group = Group::expect()?;
    let one = group.partition(name)?;
    let devices = growth(&group, one, mib)?;
    Ok(format!(
        "Enlarge   partition {name} from {} to {} MiB\n\
         On        {}\n\
         Effect    everything on it stays and goes on working meanwhile. It never shrinks again",
        one.bytes / MIB,
        steps(mib) / MIB,
        names(&devices)
    ))
}

/// Enlarges one while it is in use.
///
/// # Errors
///
/// Fails if there is no room.
pub fn grow(name: &str, mib: u64) -> Result<String, Failure> {
    let _lock = lock()?;
    let group = Group::expect()?;
    let one = group.partition(name)?;
    let devices = growth(&group, one, mib)?;
    let (path, size) = (one.device(), format!("{}b", steps(mib)));
    let mut words = vec!["--size", size.as_str()];
    if one.mirrored {
        // Otherwise, the two sides could end up on the same disk.
        words.extend(["--alloc", "cling"]);
    }
    words.push(&path);
    words.extend(devices.iter().map(String::as_str));
    run("lvextend", &words)?;
    run("resize2fs", &[&path])?;
    Ok(format!("partition {name} has {} MiB now", steps(mib) / MIB))
}

/// The device for the second side.
fn second(group: &Group, one: &Partition) -> Result<String, Failure> {
    let taken = one.disks();
    let other = |disk: &String| {
        let mut names = disk.split('+');
        names.all(|name| {
            !taken
                .iter()
                .any(|one| one.split('+').any(|one| one == name))
        })
    };
    let disks: Vec<String> = group.disks().into_iter().filter(other).collect();
    let found = on_disks(group, &disks, 1, one.bytes + EXTENT);
    let found = found.and_then(|paths| paths.into_iter().next());
    found.ok_or_else(|| {
        no_room(format!(
            "no other disk has {} MiB in one piece. Take space on another disk first",
            one.bytes / MIB + EXTENT / MIB
        ))
    })
}

/// Says what mirroring one means.
///
/// # Errors
///
/// Fails if it is not possible.
pub fn preview_mirror(name: &str) -> Result<String, Failure> {
    let group = Group::expect()?;
    let other = second(&group, plain(&group, name)?)?;
    Ok(format!(
        "Mirror    partition {name} on a second disk, {}\n\
         Effect    everything is copied there in the background and goes on working. From then\n\
         \u{20}         on, nothing is lost if one of the two disks fails",
        disk_of(&other)
    ))
}

fn plain<'a>(group: &'a Group, name: &str) -> Result<&'a Partition, Failure> {
    let one = group.partition(name)?;
    if one.mirrored {
        let text = format!("partition {name} is mirrored already");
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    Ok(one)
}

/// Keeps the data on a second disk as well from now on.
///
/// # Errors
///
/// Fails if no other disk has enough room.
pub fn mirror(name: &str) -> Result<String, Failure> {
    let _lock = lock()?;
    let group = Group::expect()?;
    let one = plain(&group, name)?;
    let other = second(&group, one)?;
    let target = format!("{GROUP}/{}", volume(&one.name));
    let words = [
        "--yes",
        "--type",
        "raid1",
        "--mirrors",
        "1",
        &target,
        &other,
    ];
    run("lvconvert", &words)?;
    Ok(format!(
        "partition {name} is being copied to {}",
        disk_of(&other)
    ))
}

/// What a damaged mirror needs: the disk is back, or another one takes its place.
fn remedy(group: &Group, name: &str) -> Result<Option<String>, Failure> {
    let one = group.partition(name)?;
    let Some(trouble) = one.trouble.as_deref().filter(|_| one.mirrored) else {
        let text = if one.trouble.is_some() {
            format!(
                "partition {name} is not mirrored, and a part of it is missing. Connect its disk \
                 again, or delete it and bring the data back from a backup"
            )
        } else {
            format!("partition {name} needs no repair")
        };
        return Err(Failure::new(ErrorCode::Conflict, text));
    };
    if trouble.contains("partial") || one.pieces.len() < 2 {
        return second(group, one).map(Some);
    }
    Ok(None)
}

/// Says what repairing one means.
///
/// # Errors
///
/// Fails if nothing can be repaired.
pub fn preview_repair(name: &str) -> Result<String, Failure> {
    let how = match remedy(&Group::expect()?, name)? {
        Some(path) => format!("the lost side is made anew on {}", disk_of(&path)),
        None => "both disks are there, and the older side is brought up to date".to_owned(),
    };
    Ok(format!(
        "Repair    the mirror of partition {name}\n\
         Steps     {how}\n\
         Effect    everything goes on working. Until it is done, the data is there only once"
    ))
}

/// Repairs the mirror.
///
/// # Errors
///
/// Fails if no other disk has enough room.
pub fn repair(name: &str) -> Result<String, Failure> {
    let _lock = lock()?;
    let group = Group::expect()?;
    let remedy = remedy(&group, name)?;
    let target = format!("{GROUP}/{}", volume(&group.partition(name)?.name));
    match remedy {
        Some(path) => run("lvconvert", &["--yes", "--repair", &target, &path])?,
        None => run("lvchange", &["--refresh", &target])?,
    };
    let group = Group::expect()?;
    let partial = |one: &Partition| {
        one.trouble
            .as_deref()
            .is_some_and(|text| text.contains("partial"))
    };
    if group.missing > 0 && !group.partitions.iter().any(partial) {
        // Nothing needs the lost disk any more.
        let _ = run("vgreduce", &["--removemissing", GROUP]);
    }
    Ok(format!(
        "the mirror of partition {name} is being brought up to date"
    ))
}

/// Says what deleting one means. Whether something uses it is checked elsewhere.
///
/// # Errors
///
/// Fails if it does not exist.
pub fn preview_delete(name: &str) -> Result<String, Failure> {
    let group = Group::expect()?;
    let one = group.partition(name)?;
    Ok(format!(
        "Delete    partition {name} with {} MiB on {}\n\
         Lost      everything that is stored on it. Nobody can bring it back\n\
         Effect    its room is free for other partitions",
        one.bytes / MIB,
        names(&one.pieces)
    ))
}

/// Deletes one with its content.
///
/// # Errors
///
/// Fails if it is in use.
pub fn delete(name: &str) -> Result<String, Failure> {
    let _lock = lock()?;
    let group = Group::expect()?;
    let one = group.partition(name)?;
    close(&one.name)?;
    let target = format!("{GROUP}/{}", volume(&one.name));
    if let Err(failure) = run("lvremove", &["--yes", &target]) {
        let _ = open(one);
        return Err(failure);
    }
    Ok(format!("partition {name} was deleted"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Stock;

    const GIB: u64 = 1024 * MIB;

    fn group(pieces: &[(&str, &str, u64)]) -> Group {
        let pieces = pieces.iter().map(|(path, disk, gib)| Stock {
            path: (*path).to_owned(),
            disk: (*disk).to_owned(),
            bytes: gib * GIB,
            free: gib * GIB,
        });
        let pieces: Vec<Stock> = pieces.collect();
        let free = pieces.iter().map(|piece| piece.free).sum();
        Group {
            number: "1".to_owned(),
            bytes: free,
            free,
            missing: 0,
            pieces,
            partitions: Vec::new(),
        }
    }

    fn wanted(gib: u64, mirror: bool, disks: &[&str]) -> Wanted {
        Wanted {
            name: Id::parse("data").unwrap(),
            mib: gib * 1024,
            disks: disks.iter().map(|disk| (*disk).to_owned()).collect(),
            mirror,
        }
    }

    #[test]
    fn a_mirror_needs_two_disks() {
        let one = group(&[("/a1", "a", 50), ("/a2", "a", 50)]);
        assert!(choose(&one, &wanted(10, true, &[])).is_err());
        let two = group(&[("/a1", "a", 50), ("/a2", "a", 90), ("/b1", "b", 20)]);
        let chosen = choose(&two, &wanted(10, true, &[])).unwrap();
        assert_eq!(chosen, ["/a2", "/b1"]);
        // No room for the notes of each side.
        assert!(choose(&two, &wanted(20, true, &[])).is_err());
        let joined = group(&[("/md", "a+b", 50), ("/b1", "b", 50)]);
        assert!(choose(&joined, &wanted(10, true, &[])).is_err());
    }

    #[test]
    fn one_piece_is_preferred() {
        let all = group(&[("/a1", "a", 50), ("/b1", "b", 90)]);
        assert_eq!(choose(&all, &wanted(60, false, &[])).unwrap(), ["/b1"]);
        assert_eq!(choose(&all, &wanted(40, false, &["a"])).unwrap(), ["/a1"]);
        assert_eq!(choose(&all, &wanted(100, false, &[])).unwrap().len(), 2);
        assert!(choose(&all, &wanted(60, false, &["a"])).is_err());
        assert!(choose(&all, &wanted(10, false, &["c"])).is_err());
    }
}
