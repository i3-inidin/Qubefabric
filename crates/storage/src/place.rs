//! Where partitions appear, and which of them new volumes use.

use std::fs::{self, DirBuilder, Permissions};
use std::io::ErrorKind;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};

use qf_service::{DATA, store};
use qf_types::{ErrorCode, Failure, Id, OrFail};
use serde::{Deserialize, Serialize};

use crate::group::{GROUP, Group, Partition};
use crate::tools::{lock, run, settle};

/// Each partition appears in a folder of its own here.
pub const BASE: &str = "/mnt/qubefabric";

/// Whose new volumes go to a partition unless somebody says otherwise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    /// Those of usual Cubes.
    Cubes,
    /// Those of virtual machines.
    Machines,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Usual {
    cubes: Option<Id>,
    machines: Option<Id>,
}

impl Usual {
    fn load() -> Result<Self, Failure> {
        let what = "cannot read which partitions are used";
        match fs::read(file()) {
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(Self::default()),
            data => {
                let data = data.or_fail(ErrorCode::Unavailable, what)?;
                serde_json::from_slice(&data).or_fail(ErrorCode::UnknownOutcome, what)
            }
        }
    }

    const fn of(&mut self, purpose: Purpose) -> &mut Option<Id> {
        match purpose {
            Purpose::Cubes => &mut self.cubes,
            Purpose::Machines => &mut self.machines,
        }
    }
}

fn file() -> PathBuf {
    Path::new(DATA).join("usual-partitions.json")
}

/// The partition for new volumes. `None` stands for the disk of the server itself.
///
/// # Errors
///
/// Fails if the note about it cannot be read.
pub fn usual(purpose: Purpose) -> Result<Option<Id>, Failure> {
    Ok(Usual::load()?.of(purpose).take())
}

/// Uses another one from now on.
///
/// # Errors
///
/// Fails if that cannot be noted.
pub fn remember(purpose: Purpose, partition: Option<Id>) -> Result<(), Failure> {
    let what = "cannot note which partition is used";
    let mut usual = Usual::load()?;
    *usual.of(purpose) = partition;
    let data = serde_json::to_vec_pretty(&usual).or_fail(ErrorCode::Invalid, what)?;
    store(&file(), &data).or_fail(ErrorCode::Unavailable, what)
}

/// The folder in which a partition appears.
#[must_use]
pub fn point(name: &Id) -> PathBuf {
    Path::new(BASE).join(name.as_str())
}

/// Name of the partition on which this path lies, whether it is open or not.
#[must_use]
pub fn partition_of(path: &Path) -> Option<Id> {
    let rest = path.strip_prefix(BASE).ok()?;
    Id::parse(rest.components().next()?.as_os_str().to_str()?).ok()
}

/// Whether a partition is open.
#[must_use]
pub fn is_there(name: &Id) -> bool {
    let point = point(name);
    let point = point.to_string_lossy();
    let list = fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
    // The fifth field is the place. Ours never contains special characters.
    list.lines()
        .any(|line| line.split(' ').nth(4) == Some(&*point))
}

/// The folder of a partition that is open.
///
/// # Errors
///
/// `Unavailable` if it is not there. Without this, data would silently go to the
/// disk of the server.
pub fn expect(name: &Id) -> Result<PathBuf, Failure> {
    if is_there(name) {
        return Ok(point(name));
    }
    let text = format!("partition {name} is not there. Is its disk connected?");
    Err(Failure::new(ErrorCode::Unavailable, text))
}

/// Fails if this path leads to a partition that is not open.
///
/// # Errors
///
/// See [`expect`].
pub fn check(path: &Path) -> Result<(), Failure> {
    if !path.starts_with(BASE) {
        return Ok(());
    }
    let name = partition_of(path).ok_or_else(|| {
        let text = format!("{BASE} is only for partitions");
        Failure::new(ErrorCode::Invalid, text)
    })?;
    expect(&name).map(|_| ())
}

/// Opens everything that is not open yet, for example after a start of the server.
/// One with a single disk left is opened as well.
///
/// # Errors
///
/// Names all that do not open. The others are open.
pub fn open_all() -> Result<(), Failure> {
    let _lock = lock()?;
    tidy();
    if Group::read()?.is_none() {
        return Ok(());
    }
    let active = run(
        "vgchange",
        &["--activate", "y", "--activationmode", "degraded", GROUP],
    );
    settle();
    let mut failures: Vec<String> = Vec::new();
    for partition in Group::read()?
        .map(|group| group.partitions)
        .unwrap_or_default()
    {
        if !is_there(&partition.name)
            && let Err(failure) = open(&partition)
        {
            failures.push(format!("partition {}: {failure}", partition.name));
        }
    }
    if failures.is_empty() {
        return Ok(());
    }
    failures.extend(active.err().map(|failure| failure.to_string()));
    Err(Failure::new(ErrorCode::Unavailable, failures.join("\n")))
}

/// Partitions that should be open and are not.
///
/// # Errors
///
/// Fails if the system does not tell.
pub fn unopened() -> Result<Vec<Id>, Failure> {
    let all = Group::read()?.map(|group| group.partitions);
    let names = all.unwrap_or_default().into_iter().map(|one| one.name);
    Ok(names.filter(|name| !is_there(name)).collect())
}

/// Partitions that are open at the moment.
#[must_use]
pub fn opened() -> Vec<Id> {
    let mut names = shown();
    names.retain(is_there);
    names.sort();
    names
}

/// Shows the content of a partition in its folder.
pub(crate) fn open(partition: &Partition) -> Result<(), Failure> {
    let what = "cannot open the partition";
    let (device, point) = (partition.device(), point(&partition.name));
    // Only repairs what is safe to repair. Otherwise opening it says what is wrong.
    let _ = run("e2fsck", &["-p", &device]);
    DirBuilder::new()
        .recursive(true)
        .mode(0o711)
        .create(&point)
        .or_fail(ErrorCode::Unavailable, what)?;
    let place = point.to_string_lossy();
    // Programs come from signed images only, never from data.
    let options = ["-t", "ext4", "-o", "nosuid,nodev,noexec"];
    let mounted = run("mount", &[&options[..], &[&device, &place]].concat());
    if mounted.is_err() {
        // Nobody may take it for the partition.
        let _ = fs::remove_dir(&point);
    }
    mounted?;
    // Others may pass through, but not look inside.
    fs::set_permissions(&point, Permissions::from_mode(0o711)).or_fail(ErrorCode::Unavailable, what)
}

/// Takes the content away again.
pub(crate) fn close(name: &Id) -> Result<(), Failure> {
    let point = point(name);
    if is_there(name) {
        run("umount", &[&point.to_string_lossy()])?;
    }
    let _ = fs::remove_dir(&point);
    Ok(())
}

/// Closes all of them. Their content stays.
fn close_all() -> Result<(), Failure> {
    for name in shown() {
        close(&name)?;
    }
    let _ = fs::remove_dir(BASE);
    Ok(())
}

/// Qubefabric leaves this server: volumes go, and everything else on the partitions
/// stays. Returns their names.
///
/// # Errors
///
/// Fails if one of them is in use.
pub fn leave() -> Result<Vec<Id>, Failure> {
    let names = shown();
    for name in names.iter().filter(|name| is_there(name)) {
        match fs::remove_dir_all(point(name).join("volumes")) {
            Err(error) if error.kind() != ErrorKind::NotFound => {
                return Err(error).or_fail(ErrorCode::Unavailable, "cannot delete the volumes");
            }
            _ => {}
        }
    }
    close_all()?;
    Ok(names)
}

/// After a restart, empty folders are left. Whoever looks for a partition must not
/// take one of them for it.
fn tidy() {
    for name in shown() {
        if !is_there(&name) {
            let _ = fs::remove_dir(point(&name));
        }
    }
}

fn shown() -> Vec<Id> {
    let list = fs::read_dir(BASE).into_iter().flatten().flatten();
    list.filter_map(|entry| Id::parse(entry.file_name().to_str()?).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_lead_to_partitions() {
        let of = |path| partition_of(Path::new(path)).map(|name| name.to_string());
        assert_eq!(of("/mnt/qubefabric/data/logs").as_deref(), Some("data"));
        assert_eq!(of("/mnt/qubefabric/data").as_deref(), Some("data"));
        assert_eq!(of("/mnt/qubefabric"), None);
        assert_eq!(of("/srv/data"), None);
        assert!(check(Path::new("/srv/data")).is_ok());
        assert!(check(Path::new("/mnt/qubefabric")).is_err());
        assert!(check(Path::new("/mnt/qubefabric/never-there/a")).is_err());
    }
}
