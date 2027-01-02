//! The folder in which backups and logs get their places.
//!
//! A person decides once where it is. From then on, only names inside of it are
//! needed, and folders that are missing are created.

use std::fs::{self, Permissions};
use std::io::ErrorKind;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};

use qf_audit::location;
use qf_runtime::space;
use qf_service::{DATA, RUN, store};
use qf_storage::{BASE, check, disks_below, expect, partition_of};
use qf_types::{ErrorCode, Failure, OrFail};
use serde_json::{Value, json};

/// Where it is until somebody decides otherwise.
pub const USUAL: &str = "/srv/qubefabric-data";
const WHAT: &str = "folder for backups and logs";
/// Folders of the system. Nobody looks for data there.
const SYSTEM: [&str; 11] = [
    "/bin", "/boot", "/dev", "/etc", "/lib", "/lib64", "/proc", "/run", "/sbin", "/sys", "/usr",
];
/// File systems on disks of this server. Others could keep one waiting.
const KINDS: [&str; 6] = ["btrfs", "ext3", "ext4", "f2fs", "xfs", "zfs"];
/// Places of disks that serve something else.
const HIDDEN: [&str; 5] = [
    "/boot",
    "/run",
    "/snap",
    "/var/lib/containers",
    "/var/lib/docker",
];
const MIB: u64 = 1024 * 1024;

/// The present one. It need not exist yet.
pub fn folder() -> Result<PathBuf, Failure> {
    match fs::read_to_string(file()) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(USUAL.into()),
        text => Ok(text.or_fail(ErrorCode::Unavailable, WHAT)?.into()),
    }
}

/// Finds the place for a name inside of it. A full path counts as well if it leads
/// there or to a partition.
pub fn inside(name: &str) -> Result<PathBuf, Failure> {
    let root = match partition_of(Path::new(name.trim())) {
        Some(partition) => expect(&partition)?,
        None => folder()?,
    };
    check(&root)?;
    if root != Path::new(USUAL) && !root.is_dir() {
        let text = format!("{} is not there. Is its disk connected?", root.display());
        return Err(Failure::new(ErrorCode::Unavailable, text));
    }
    let path = root.join(name.trim());
    let Ok(rest) = path.strip_prefix(&root) else {
        return Err(refuse(format!(
            "{name} lies outside of {}, the folder for backups and logs.\n\
             Name a folder inside of it, or choose another one first: qf storage set <folder>",
            root.display()
        )));
    };
    let rest = plain(rest).filter(|rest| rest != Path::new(""));
    let rest = rest.ok_or_else(|| refuse(format!("{name:?} is no name of a folder")))?;
    let path = root.join(rest);
    present(&path)?;
    if path.starts_with(DATA) || path.starts_with(location()?) {
        let text = "this folder belongs to Qubefabric itself, please choose another one";
        return Err(refuse(text));
    }
    Ok(path)
}

/// The part of a path that exists already. It must be a folder and no detour.
pub fn present(path: &Path) -> Result<&Path, Failure> {
    let there = path
        .ancestors()
        .find(|part| part.symlink_metadata().is_ok())
        .unwrap_or(Path::new("/"));
    let real = there.canonicalize();
    let real = real.or_fail(ErrorCode::Invalid, "cannot look at the folder")?;
    if !path.is_absolute() || real != there || !real.is_dir() {
        let text = format!("{} is not the full path of a folder", there.display());
        return Err(refuse(text));
    }
    Ok(there)
}

/// Whether it lies on the same disk as the server itself, or would.
pub fn is_on_own_disk(path: &Path) -> bool {
    let device = |path: &Path| path.metadata().map(|data| data.dev()).ok();
    let own = disks_below(Path::new(DATA));
    present(path).is_ok_and(|there| {
        let disks = disks_below(there);
        if own.is_empty() || disks.is_empty() {
            return device(there) == device(Path::new(DATA));
        }
        // Several partitions can lie on the same disk.
        disks.is_subset(&own)
    })
}

/// Creates everything that is missing. Others may pass through, but not look inside.
pub fn create(path: &Path) -> Result<(), Failure> {
    let there = present(path)?;
    let missing: Vec<&Path> = path.ancestors().take_while(|part| *part != there).collect();
    for part in missing.into_iter().rev() {
        let what = format!("cannot create {}", part.display());
        fs::create_dir(part)
            .and_then(|()| fs::set_permissions(part, Permissions::from_mode(0o711)))
            .or_fail(ErrorCode::Unavailable, &what)?;
    }
    Ok(())
}

/// A line for a preview if the folder is not there yet.
pub fn note_new(path: &Path) -> &'static str {
    if path.is_dir() {
        ""
    } else {
        "\nCreated   the folder is not there yet"
    }
}

/// Changes when somebody chooses another one.
pub fn revision() -> Result<String, Failure> {
    Ok(folder()?.display().to_string())
}

fn parse(to: &str) -> Result<PathBuf, Failure> {
    let text = to.trim();
    let rest = text.strip_prefix('/').map(Path::new).and_then(plain);
    let path = rest.map(|rest| Path::new("/").join(rest));
    let path = path.ok_or_else(|| refuse(format!("{to:?} is not the full path of a folder")))?;
    let system = SYSTEM.iter().any(|folder| path.starts_with(folder));
    if system || path == Path::new("/") || path.starts_with(DATA) || path.starts_with(RUN) {
        let text = format!(
            "{} belongs to the system or to Qubefabric itself, please choose another one",
            path.display()
        );
        return Err(refuse(text));
    }
    check(&path)?;
    present(&path)?;
    Ok(path)
}

/// Says what another folder means.
pub fn preview(to: &str) -> Result<String, Failure> {
    let (before, path) = (folder()?, parse(to)?);
    if before == path && path.is_dir() {
        let text = "this is the folder for backups and logs already";
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    // What is free changes all the time. The confirmed text has to stay the same.
    let (_, total) = space(present(&path)?)?;
    let warning = if is_on_own_disk(&path) {
        "\nWARNING   this is the disk of the server itself. If it fails, backups on it are\n\
         \u{20}         lost as well"
    } else {
        ""
    };
    Ok(format!(
        "Use       {} for backups and logs{}\n\
         Before    {}\n\
         Disk      {} MiB in all\n\
         Effect    backups and logs get folders of their own in it. Only names are needed\n\
         \u{20}         for that from now on\n\
         Not       what is elsewhere already. It stays there and is used until somebody\n\
         \u{20}         moves the logs or changes the daily backup{warning}",
        path.display(),
        note_new(&path),
        before.display(),
        total / MIB
    ))
}

/// Uses another folder from now on.
pub fn set(to: &str) -> Result<String, Failure> {
    let path = parse(to)?;
    create(&path)?;
    let text = path.display().to_string();
    store(&file(), text.as_bytes()).or_fail(ErrorCode::Unavailable, WHAT)?;
    Ok(format!("backups and logs get their places in {text}"))
}

/// A line for the state of the server.
pub fn about() -> Result<String, Failure> {
    let folder = folder()?;
    let state = if folder.is_dir() {
        ""
    } else if folder == Path::new(USUAL) {
        ", created when it is needed"
    } else {
        ". IT IS NOT THERE, is its disk connected?"
    };
    Ok(format!(
        "Storage   {}, for backups and logs{state}",
        folder.display()
    ))
}

/// The folder and the disks of this server, as data.
pub fn data() -> Result<Value, Failure> {
    let folder = folder()?;
    let room = present(&folder).and_then(space).ok();
    Ok(json!({
        "folder": folder.display().to_string(),
        "exists": folder.is_dir(),
        "usual": folder == Path::new(USUAL),
        "ownDisk": is_on_own_disk(&folder),
        "freeMib": room.map(|(free, _)| free / MIB),
        "totalMib": room.map(|(_, total)| total / MIB),
        "disks": disks(),
    }))
}

/// All disks of this server that can take data, each with a place on it.
fn disks() -> Vec<Value> {
    let text = fs::read_to_string("/proc/self/mounts").unwrap_or_default();
    let mut places = places(&text);
    // The shortest path is the disk itself. Others show a part of it once more.
    places.sort_by_key(|place| place.as_os_str().len());
    let mut known = Vec::new();
    let mut all = Vec::new();
    for place in places {
        let Some(device) = place.metadata().ok().map(|data| data.dev()) else {
            continue;
        };
        let Ok((free, total)) = space(&place) else {
            continue;
        };
        if known.contains(&device) || !place.is_dir() {
            continue;
        }
        known.push(device);
        let own = is_on_own_disk(&place);
        let folder = if place == Path::new("/") {
            USUAL.into()
        } else if place.starts_with(BASE) {
            place.clone()
        } else {
            place.join("qubefabric-data")
        };
        all.push(json!({
            "at": place.display().to_string(),
            "folder": folder.display().to_string(),
            "own": own,
            "freeMib": free / MIB,
            "totalMib": total / MIB,
        }));
    }
    all
}

/// Where the kernel shows disks, from its own list.
fn places(text: &str) -> Vec<PathBuf> {
    let place = |line: &str| {
        let mut words = line.split(' ').skip(1);
        let (at, kind) = (words.next()?, words.next()?);
        // The kernel writes a space like this.
        let at = PathBuf::from(at.replace("\\040", " "));
        let hidden = at.starts_with(DATA) || HIDDEN.iter().any(|folder| at.starts_with(folder));
        (KINDS.contains(&kind) && !hidden).then_some(at)
    };
    text.lines().filter_map(place).collect()
}

/// The same path without anything but names, if it leads nowhere else.
fn plain(path: &Path) -> Option<PathBuf> {
    let text = path.to_str()?;
    let mut parts = path.components();
    let names = parts.all(|part| matches!(part, Component::Normal(_)));
    (names && !text.contains(char::is_control)).then(|| path.components().collect())
}

fn refuse(text: impl Into<String>) -> Failure {
    Failure::new(ErrorCode::Invalid, text)
}

fn file() -> PathBuf {
    Path::new(DATA).join("storage")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_leads_nowhere_else() {
        let same = |text| plain(Path::new(text)) == Some(PathBuf::from("a/b"));
        assert!(same("a/b") && same("a//b/") && same("a/./b"));
        for text in ["../a", "a/../b", "/a", "a\nb"] {
            assert_eq!(plain(Path::new(text)), None, "{text}");
        }
    }

    #[test]
    fn folders_of_the_system_are_refused() {
        for text in ["", "srv", "/", "/etc/data", "/run", "/srv/../etc", DATA] {
            assert!(parse(text).is_err(), "{text}");
        }
    }

    #[test]
    fn disks_are_told_from_everything_else() {
        let text = "/dev/sda1 / ext4 rw 0 0\nproc /proc proc rw 0 0\n\
                    /dev/sdb1 /srv/a\\040disk xfs rw 0 0\n/dev/sda2 /boot ext4 rw 0 0\n\
                    nas:/data /mnt/nas nfs4 rw 0 0\n";
        let wanted: Vec<PathBuf> = vec!["/".into(), "/srv/a disk".into()];
        assert_eq!(places(text), wanted);
    }
}
