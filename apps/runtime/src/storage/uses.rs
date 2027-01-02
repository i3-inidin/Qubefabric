//! What partitions are used for.

use std::path::{Path, PathBuf};

use qf_audit::location;
use qf_runtime::space;
use qf_storage::{Purpose, expect, is_there, partition_of, point, remember, usual};
use qf_types::{ErrorCode, Failure, Id, OrFail};
use qf_volume::Volume;

use crate::{backup, root, unknown};

const OWN: &str = "the disk of the server itself";

/// For people: a partition, or the disk of the server itself.
pub(super) fn called(partition: Option<&Id>) -> String {
    partition.map_or_else(|| OWN.to_owned(), |name| format!("partition {name}"))
}

/// Reads the name of a partition that is there. Nothing stands for the disk of the
/// server itself.
pub(super) fn parse(name: &str) -> Result<Option<Id>, Failure> {
    if name.is_empty() {
        return Ok(None);
    }
    let name = Id::parse(name).or_fail(ErrorCode::Invalid, "name of the partition")?;
    expect(&name)?;
    Ok(Some(name))
}

pub(super) fn revision() -> Result<String, Failure> {
    let name = |purpose| Ok::<_, Failure>(called(usual(purpose)?.as_ref()));
    Ok(format!(
        " {}/{}/{}/{}",
        name(Purpose::Cubes)?,
        name(Purpose::Machines)?,
        root::revision()?,
        location()?.display()
    ))
}

/// Everything that needs this partition, for people.
pub(super) fn of(name: &Id) -> Result<Vec<String>, Failure> {
    let mut all = Vec::new();
    if usual(Purpose::Cubes)?.as_ref() == Some(name) {
        all.push("new volumes of Cubes".to_owned());
    }
    if usual(Purpose::Machines)?.as_ref() == Some(name) {
        all.push("new volumes of virtual machines".to_owned());
    }
    if has_backups(name) {
        all.push("backups".to_owned());
    }
    if partition_of(&location()?).as_ref() == Some(name) {
        all.push("logs".to_owned());
    }
    for volume in Volume::all()? {
        if volume.place() == Some(name) {
            all.push(format!("volume {} of cube {}", volume.name, volume.cube));
        }
    }
    Ok(all)
}

/// Whether backups get their places here.
pub(super) fn has_backups(name: &Id) -> bool {
    let plan: Option<PathBuf> = backup::folder().ok().flatten();
    let folders = [root::folder().ok(), plan];
    let mut folders = folders.iter().flatten();
    folders.any(|folder| partition_of(folder).as_ref() == Some(name))
}

/// So many percent of it are filled, if it is open.
pub(super) fn filled(name: &Id) -> Option<u64> {
    let (free, total) = is_there(name).then(|| space(&point(name)).ok()).flatten()?;
    Some(total.saturating_sub(free).saturating_mul(100) / total.max(1))
}

/// Fails if something needs it.
pub(super) fn unused(name: &str) -> Result<(), Failure> {
    let name = Id::parse(name).or_fail(ErrorCode::Invalid, "name of the partition")?;
    let uses = of(&name)?;
    if uses.is_empty() {
        return Ok(());
    }
    let text = format!(
        "partition {name} is needed for: {}.\nMove them to another place first",
        uses.join(", ")
    );
    Err(Failure::new(ErrorCode::Conflict, text))
}

fn kind(purpose: &str) -> Option<(Purpose, &'static str)> {
    match purpose {
        "cubes" => Some((Purpose::Cubes, "Cubes")),
        "machines" => Some((Purpose::Machines, "virtual machines")),
        _ => None,
    }
}

/// Where backups and logs go if a person names no partition.
fn folder(partition: Option<&Id>) -> PathBuf {
    partition.map_or_else(|| PathBuf::from(root::USUAL), point)
}

/// Says what using it for something means.
pub(super) fn preview(purpose: &str, name: &str) -> Result<String, Failure> {
    let partition = parse(name)?;
    if purpose == "backups" {
        let folder = folder(partition.as_ref());
        let text = root::preview(&folder.display().to_string())?;
        return Ok(match backup::folder()? {
            None => text,
            Some(before) => format!(
                "{text}\n\
                 Daily     backups go to {} from now on\n\
                 Earlier   ones stay in {}",
                moved(&before, &folder).display(),
                before.display()
            ),
        });
    }
    let (kind, whose) = kind(purpose).ok_or_else(unknown)?;
    let before = usual(kind)?;
    if before == partition {
        let text = format!("new volumes of {whose} are created there already");
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    Ok(format!(
        "Use       {} for new volumes of {whose}\n\
         Before    {}\n\
         Not       volumes that are there already. They stay where they are until somebody\n\
         \u{20}         moves them, one by one\n\
         Unless    the settings of a Cube name another partition",
        called(partition.as_ref()),
        called(before.as_ref())
    ))
}

/// The folder keeps its name on the other place.
fn moved(before: &Path, to: &Path) -> PathBuf {
    to.join(before.file_name().unwrap_or("backups".as_ref()))
}

/// Uses it for that from now on.
pub(super) fn set(purpose: &str, name: &str) -> Result<String, Failure> {
    let partition = parse(name)?;
    if purpose == "backups" {
        let folder = folder(partition.as_ref());
        let before = backup::folder()?;
        let text = root::set(&folder.display().to_string())?;
        if let Some(before) = before {
            backup::go_to(moved(&before, &folder))?;
        }
        return Ok(text);
    }
    let (kind, whose) = kind(purpose).ok_or_else(unknown)?;
    let text = format!(
        "new volumes of {whose} are created on {}",
        called(partition.as_ref())
    );
    remember(kind, partition)?;
    Ok(text)
}
