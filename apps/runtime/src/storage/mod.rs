//! Disks and partitions, as an administrator orders them.
//!
//! What a partition is used for is decided here. How it is made is up to
//! `qf-storage`.

mod data;
mod travel;
mod uses;

use std::collections::BTreeMap;
use std::thread::sleep;
use std::time::Duration;

use qf_crypto::digest;
use qf_storage::{
    Group, Wanted, create, delete, devices, give_back, grow, mirror, missing, open_all,
    preview_create, preview_delete, preview_give_back, preview_grow, preview_mirror,
    preview_repair, preview_take, repair, take, unopened,
};
use qf_types::{ErrorCode, Failure, Id, OrFail};

use crate::{system, unknown, volumes};

pub use data::{data, list};
pub use travel::work;

/// So often, somebody looks whether all partitions are open.
const INTERVAL: Duration = Duration::from_secs(60);

/// Whether this is about them.
pub fn knows(words: &[&str]) -> bool {
    let first = words.first().copied().unwrap_or_default();
    first.starts_with("space-")
        || first.starts_with("partition-")
        || ["spaces", "volume-move"].contains(&first)
}

/// Changes with everything that an order depends on.
pub fn base(words: &[&str]) -> Result<String, Failure> {
    if let ["volume-move", cube, name, _] = words {
        return volumes::revision(cube, name);
    }
    let group = Group::read()?;
    let mut text = group.map_or_else(|| "none".to_owned(), |group| group.number);
    for disk in devices()? {
        for piece in &disk.pieces {
            text.push_str(&format!(
                " {}/{}/{:?}",
                piece.name, piece.bytes, piece.state
            ));
        }
    }
    text.push_str(&uses::revision()?);
    Ok(digest(text.as_bytes()).to_string())
}

fn wanted(name: &str, size: &str, how: &str, disks: &[&str]) -> Result<Wanted, Failure> {
    Ok(Wanted {
        name: Id::parse(name).or_fail(ErrorCode::Invalid, "name of the partition")?,
        mib: mib(size)?,
        disks: disks.iter().map(|disk| (*disk).to_owned()).collect(),
        mirror: how == "mirror",
    })
}

fn mib(size: &str) -> Result<u64, Failure> {
    let size = size.parse().ok().filter(|mib| *mib <= 1 << 40);
    size.ok_or_else(|| Failure::new(ErrorCode::Invalid, "the size is a number of MiB"))
}

/// Says what an order would do.
pub fn check(words: &[&str]) -> Result<String, Failure> {
    match words {
        ["space-take", what] => preview_take(what),
        ["space-return", what] => preview_give_back(what),
        ["partition-add", name, size, how, disks @ ..] => {
            preview_create(&wanted(name, size, how, disks)?)
        }
        ["partition-grow", name, size] => preview_grow(name, mib(size)?),
        ["partition-mirror", name] => preview_mirror(name),
        ["partition-repair", name] => preview_repair(name),
        ["partition-delete", name] => {
            uses::unused(name)?;
            preview_delete(name)
        }
        ["partition-use", purpose, name] => uses::preview(purpose, name),
        ["volume-move", cube, name, to] => travel::preview(cube, name, to),
        _ => Err(unknown()),
    }
}

/// Carries an order out.
pub fn run(words: &[&str]) -> Result<String, Failure> {
    match words {
        ["spaces"] => list(),
        ["space-take", what] => {
            let packages = missing();
            if !packages.is_empty() {
                system::provide(&packages)?;
            }
            take(what)
        }
        ["space-return", what] => give_back(what),
        ["partition-add", name, size, how, disks @ ..] => create(&wanted(name, size, how, disks)?),
        ["partition-grow", name, size] => grow(name, mib(size)?),
        ["partition-mirror", name] => mirror(name),
        ["partition-repair", name] => repair(name),
        ["partition-delete", name] => {
            uses::unused(name)?;
            delete(name)
        }
        ["partition-use", purpose, name] => uses::set(purpose, name),
        ["volume-move", cube, name, to] => travel::begin(cube, name, to),
        _ => Err(unknown()),
    }
}

/// Opens partitions again that were closed, for example because their disk was away.
pub fn keep() {
    loop {
        if unopened().is_ok_and(|names| !names.is_empty()) {
            // What does not open is told as an alert.
            let _ = open_all();
        }
        sleep(INTERVAL);
    }
}

/// What somebody should hear of, with a name for each. `limit` says from how many
/// percent on a partition with backups counts as full.
pub fn concerns(limit: u64) -> BTreeMap<String, String> {
    let mut all = BTreeMap::new();
    let Ok(Some(group)) = Group::read() else {
        return all;
    };
    if group.missing > 0 {
        let text = "A disk with a part of the space for partitions is not there";
        all.insert("disks".to_owned(), text.to_owned());
    }
    for one in &group.partitions {
        let name = &one.name;
        let text = if !qf_storage::is_there(name) {
            Some(format!("Partition {name} is not there"))
        } else if one.trouble.is_some() && one.mirrored {
            Some(format!(
                "One of the two disks of partition {name} has failed. Its data is there only once"
            ))
        } else {
            one.trouble
                .as_ref()
                .map(|trouble| format!("Partition {name}: {trouble}"))
        };
        all.extend(text.map(|text| (format!("partition {name}"), text)));
        if let Some(used) = uses::filled(name).filter(|used| limit > 0 && *used >= limit)
            && uses::has_backups(name)
        {
            let text = format!("Partition {name} with the backups is {used} % full");
            all.insert(format!("room {name}"), text);
        }
    }
    all
}
