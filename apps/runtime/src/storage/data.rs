//! Disks and partitions, as data and for people.

use qf_audit::location;
use qf_runtime::space;
use qf_storage::{
    Device, Group, Partition, Purpose, State, devices, disks_below, is_there, missing,
    partition_of, point, usual,
};
use qf_types::{Failure, Id};
use serde_json::{Value, json};
use std::path::Path;

use super::travel::{latest, word};
use super::uses::{called, of};
use crate::root;

const MIB: u64 = 1024 * 1024;

/// Everything about them, together with the folder for backups and logs.
pub fn data() -> Result<Value, Failure> {
    let group = Group::read()?;
    let mut data = root::data()?;
    data["devices"] = devices()?.iter().map(device).collect();
    data["missing"] = json!(missing());
    data["moving"] = latest();
    data["logs"] = json!(partition_of(&location()?).map(|name| name.to_string()));
    data["backups"] = json!(partition_of(&root::folder()?).map(|name| name.to_string()));
    for purpose in [Purpose::Cubes, Purpose::Machines] {
        data[word(purpose)] = json!(usual(purpose)?.map(|name| name.to_string()));
    }
    data["space"] = match &group {
        None => Value::Null,
        Some(group) => json!({
            "sizeMib": group.bytes / MIB,
            "freeMib": group.free / MIB,
            "missing": group.missing,
            "pieces": group.pieces.iter().map(|piece| json!({
                "path": piece.path,
                "disk": piece.disk,
                "sizeMib": piece.bytes / MIB,
                "freeMib": piece.free / MIB,
            })).collect::<Vec<Value>>(),
        }),
    };
    let partitions = group.map(|group| group.partitions).unwrap_or_default();
    let partitions: Result<Vec<Value>, Failure> = partitions.iter().map(partition).collect();
    data["partitions"] = partitions?.into();
    Ok(data)
}

fn device(device: &Device) -> Value {
    let pieces = device.pieces.iter().map(|piece| {
        json!({
            "name": piece.name,
            "sizeMib": piece.bytes / MIB,
            "state": piece.state.name(),
            "holds": piece.holds,
            "at": piece.at,
        })
    });
    json!({
        "path": device.path,
        "model": device.model,
        "sizeMib": device.bytes / MIB,
        "solid": device.solid,
        "joined": device.joined,
        "whole": device.whole,
        "pieces": pieces.collect::<Vec<Value>>(),
    })
}

fn room(name: &Id) -> Option<(u64, u64)> {
    is_there(name).then(|| space(&point(name)).ok()).flatten()
}

fn partition(one: &Partition) -> Result<Value, Failure> {
    let room = room(&one.name);
    Ok(json!({
        "name": one.name.as_str(),
        "sizeMib": one.bytes / MIB,
        "freeMib": room.map(|(free, _)| free / MIB),
        "folder": point(&one.name).display().to_string(),
        "open": is_there(&one.name),
        "mirrored": one.mirrored,
        "disks": one.disks(),
        "percent": one.percent,
        "trouble": one.trouble,
        "uses": of(&one.name)?,
    }))
}

/// For people.
pub fn list() -> Result<String, Failure> {
    let mut lines = Vec::new();
    for disk in devices()? {
        lines.push(format!(
            "Disk      {} {}, {} GiB",
            disk.path,
            disk.model,
            disk.bytes / MIB / 1024
        ));
        for piece in &disk.pieces {
            let state = match piece.state {
                State::Used => "in use",
                State::Ours => "space for partitions",
                State::Idle => "not in use",
                State::Free => "free",
            };
            lines.push(format!(
                "          {:<28} {:>7} GiB  {state} {} {}",
                piece.name,
                piece.bytes / MIB / 1024,
                piece.holds,
                piece.at.join(" ")
            ));
        }
    }
    let Some(group) = Group::read()? else {
        lines.push(
            "Space     none was given yet. To change that: qf storage take <name>".to_owned(),
        );
        return Ok(trimmed(&lines));
    };
    lines.push(format!(
        "Space     {} MiB, {} MiB of it are free",
        group.bytes / MIB,
        group.free / MIB
    ));
    for one in &group.partitions {
        let how = if one.mirrored { "mirrored on" } else { "on" };
        let state = match (&one.trouble, one.percent) {
            (Some(trouble), _) => format!(", DAMAGED: {trouble}"),
            (None, Some(percent)) if percent < 100 => format!(", {percent} % are copied"),
            _ => String::new(),
        };
        let uses = of(&one.name)?;
        let uses = if uses.is_empty() {
            "nothing yet".to_owned()
        } else {
            uses.join(", ")
        };
        lines.push(format!(
            "Partition {}, {} MiB, {how} {}{state}\n          for {uses}",
            one.name,
            one.bytes / MIB,
            one.disks().join(" and ")
        ));
    }
    for (purpose, whose) in [(Purpose::Cubes, "Cubes"), (Purpose::Machines, "machines")] {
        let place = called(usual(purpose)?.as_ref());
        lines.push(format!("New       volumes of {whose} go to {place}"));
    }
    for (folder, what) in [(root::folder()?, "Backups"), (location()?, "Logs")] {
        lines.push(format!("{what:<9} {}{}", folder.display(), disks(&folder)));
    }
    Ok(trimmed(&lines))
}

fn disks(folder: &Path) -> String {
    let disks: Vec<String> = disks_below(folder).into_iter().collect();
    if disks.is_empty() {
        return String::new();
    }
    format!(", on {}", disks.join(" and "))
}

fn trimmed(lines: &[String]) -> String {
    let lines: Vec<&str> = lines.iter().map(|line| line.trim_end()).collect();
    lines.join("\n")
}
