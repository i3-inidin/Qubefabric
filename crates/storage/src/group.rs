//! The space that Qubefabric was given, and what it was divided into.

use qf_types::{ErrorCode, Failure, Id, OrFail};
use serde_json::Value;

use crate::device::disk_of;
use crate::tools::{missing, run};

/// Name of the volume group.
pub const GROUP: &str = "qubefabric";
/// Before the name of each partition. Some names mean something to LVM.
const PREFIX: &str = "p-";
/// Space is given in steps of this size.
pub(crate) const EXTENT: u64 = 4 * 1024 * 1024;

/// All of the space.
#[derive(Debug, Clone)]
pub struct Group {
    /// Changes with every change.
    pub number: String,
    /// All of it.
    pub bytes: u64,
    /// Not divided yet.
    pub free: u64,
    /// So many of its pieces are not there.
    pub missing: u64,
    /// What it consists of.
    pub pieces: Vec<Stock>,
    /// What it was divided into.
    pub partitions: Vec<Partition>,
}

/// A piece of a disk that was given.
#[derive(Debug, Clone)]
pub struct Stock {
    /// The device.
    pub path: String,
    /// Name of the disk, such as `sda`.
    pub disk: String,
    /// Its size.
    pub bytes: u64,
    /// Not divided yet.
    pub free: u64,
}

/// A part of the space with a name.
#[derive(Debug, Clone)]
pub struct Partition {
    /// Its name.
    pub name: Id,
    /// Its size.
    pub bytes: u64,
    /// Whether its data is there twice, on different disks.
    pub mirrored: bool,
    /// Devices on which it lies.
    pub pieces: Vec<String>,
    /// How much of it is the same on both disks.
    pub percent: Option<u64>,
    /// What is wrong with it, in the words of the system.
    pub trouble: Option<String>,
}

impl Partition {
    /// The device with its content.
    #[must_use]
    pub fn device(&self) -> String {
        device(&self.name)
    }

    /// Names of its disks.
    #[must_use]
    pub fn disks(&self) -> Vec<String> {
        let mut disks: Vec<String> = self.pieces.iter().map(|path| disk_of(path)).collect();
        disks.sort();
        disks.dedup();
        disks
    }
}

/// The device with the content of a partition.
pub(crate) fn device(name: &Id) -> String {
    format!("/dev/{GROUP}/{PREFIX}{name}")
}

/// What LVM calls a partition.
pub(crate) fn volume(name: &Id) -> String {
    format!("{PREFIX}{name}")
}

impl Group {
    /// Reads the present state. `None` if no space was given yet.
    ///
    /// # Errors
    ///
    /// Fails if the system does not tell.
    pub fn read() -> Result<Option<Self>, Failure> {
        if missing().iter().any(|package| package == "lvm2") {
            return Ok(None);
        }
        let fields = "vg_seqno,vg_size,vg_free,vg_missing_pv_count";
        let Some(group) = report("vgs", "vg", fields, &[])?.into_iter().next() else {
            return Ok(None);
        };
        let pieces = report("pvs", "pv", "pv_name,pv_size,pv_free", &[])?;
        let pieces = pieces
            .iter()
            .filter(|one| text(one, "pv_name").starts_with('/'));
        let pieces = pieces.map(|one| Stock {
            path: text(one, "pv_name").to_owned(),
            disk: disk_of(text(one, "pv_name")),
            bytes: number(one, "pv_size"),
            free: number(one, "pv_free"),
        });
        let fields = "lv_name,lv_size,segtype,devices,sync_percent,lv_health_status";
        Ok(Some(Self {
            number: text(&group, "vg_seqno").to_owned(),
            bytes: number(&group, "vg_size"),
            free: number(&group, "vg_free"),
            missing: number(&group, "vg_missing_pv_count"),
            pieces: pieces.collect(),
            partitions: partitions(&report("lvs", "lv", fields, &["--all"])?),
        }))
    }

    /// The same, if there is any space.
    ///
    /// # Errors
    ///
    /// `Conflict` if nobody has given any.
    pub fn expect() -> Result<Self, Failure> {
        Self::read()?.ok_or_else(|| {
            let text = "there is no space for partitions yet. Take a free part of a disk first";
            Failure::new(ErrorCode::Conflict, text)
        })
    }

    /// Finds a partition.
    ///
    /// # Errors
    ///
    /// `Invalid` if there is none of this name.
    pub fn partition(&self, name: &str) -> Result<&Partition, Failure> {
        let mut all = self.partitions.iter();
        all.find(|one| one.name.as_str() == name).ok_or_else(|| {
            let text = format!("there is no partition {name}");
            Failure::new(ErrorCode::Invalid, text)
        })
    }

    /// Names of all disks with a piece, each one once.
    #[must_use]
    pub fn disks(&self) -> Vec<String> {
        let mut disks: Vec<String> = self.pieces.iter().map(|one| one.disk.clone()).collect();
        disks.sort();
        disks.dedup();
        disks
    }
}

fn text<'a>(value: &'a Value, name: &str) -> &'a str {
    value[name].as_str().unwrap_or_default()
}

fn number(value: &Value, name: &str) -> u64 {
    let text = text(value, name);
    let whole = text.split('.').next().unwrap_or_default();
    whole.parse().unwrap_or(0)
}

fn report(program: &str, kind: &str, fields: &str, more: &[&str]) -> Result<Vec<Value>, Failure> {
    let select = format!("vg_name={GROUP}");
    let mut words = vec!["--reportformat", "json", "--units", "b", "--nosuffix"];
    words.extend(["--select", &select, "--options", fields]);
    words.extend(more);
    let text = run(program, &words)?;
    let value: Value =
        serde_json::from_str(&text).or_fail(ErrorCode::Unavailable, "cannot read the space")?;
    let list = value["report"][0][kind].as_array().cloned();
    Ok(list.unwrap_or_default())
}

/// One line stands for a part of a partition. The two sides of a mirror have names
/// of their own in brackets.
fn partitions(lines: &[Value]) -> Vec<Partition> {
    let mut all: Vec<Partition> = Vec::new();
    for line in lines {
        let Some(name) = text(line, "lv_name").strip_prefix(PREFIX) else {
            continue;
        };
        let Ok(name) = Id::parse(name) else { continue };
        if all.iter().any(|known| known.name == name) {
            continue;
        }
        let own = volume(&name);
        let side = format!("[{own}_rimage_");
        let mine = |line: &&Value| {
            let name = text(line, "lv_name");
            name == own || name.starts_with(&side)
        };
        let mut pieces: Vec<String> = Vec::new();
        for part in lines.iter().filter(mine) {
            for device in text(part, "devices").split(',') {
                let path = device.split('(').next().unwrap_or_default();
                if path.starts_with('/') && !pieces.iter().any(|known| known == path) {
                    pieces.push(path.to_owned());
                }
            }
        }
        let trouble = Some(text(line, "lv_health_status")).filter(|text| !text.is_empty());
        let percent = text(line, "sync_percent");
        all.push(Partition {
            name,
            bytes: number(line, "lv_size"),
            mirrored: text(line, "segtype").starts_with("raid1"),
            pieces,
            percent: (!percent.is_empty()).then(|| number(line, "sync_percent")),
            trouble: trouble.map(str::to_owned),
        });
    }
    all.sort_by(|one, other| one.name.cmp(&other.name));
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn partitions_are_put_together() {
        let line = |name: &str, kind: &str, devices: &str, percent: &str| {
            json!({
                "lv_name": name, "lv_size": "1073741824", "segtype": kind, "devices": devices,
                "sync_percent": percent, "lv_health_status": ""
            })
        };
        let lines = [
            line("p-logs", "linear", "/dev/sda4(0)", ""),
            line("p-logs", "linear", "/dev/sdb2(5)", ""),
            line(
                "p-data",
                "raid1",
                "p-data_rimage_0(0),p-data_rimage_1(0)",
                "42.17",
            ),
            line("[p-data_rimage_0]", "linear", "/dev/sda4(1)", ""),
            line("[p-data_rmeta_0]", "linear", "/dev/sda4(0)", ""),
            line("[p-data_rimage_1]", "linear", "/dev/sdb4(1)", ""),
            line("other", "linear", "/dev/sdb4(1)", ""),
        ];
        let all = partitions(&lines);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].pieces, ["/dev/sda4", "/dev/sdb4"]);
        assert_eq!((all[0].mirrored, all[0].percent), (true, Some(42)));
        assert_eq!(all[1].pieces, ["/dev/sda4", "/dev/sdb2"]);
        assert_eq!((all[1].mirrored, all[1].bytes), (false, 1 << 30));
    }
}
