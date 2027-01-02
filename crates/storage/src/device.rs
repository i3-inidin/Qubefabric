//! What disks there are, and what of them nobody uses.

use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use qf_service::DATA;
use qf_types::{ErrorCode, Failure, OrFail};
use rustix::fs::{Mode, OFlags, open};
use serde_json::Value;

use crate::group::Group;
use crate::place::BASE;
use crate::table::{SECTOR, gaps};
use crate::tools::run;

/// Less is not worth a partition.
pub(crate) const LEAST: u64 = 1024 * 1024 * 1024;
/// What the kernel shows about a device.
/// Without the name, partitions would not appear below their disk.
const COLUMNS: &str =
    "NAME,PATH,KNAME,TYPE,SIZE,RO,MODEL,ROTA,FSTYPE,MOUNTPOINTS,PTTYPE,PARTTYPE,LABEL";

/// A disk, or several that the system has joined to one.
#[derive(Debug, Clone)]
pub struct Device {
    /// Such as `/dev/sda`.
    pub path: String,
    /// What its maker calls it.
    pub model: String,
    /// Its size.
    pub bytes: u64,
    /// Whether it has no moving parts.
    pub solid: bool,
    /// Whether the system has joined it from several.
    pub joined: bool,
    /// Kind of its partition table, if it has one.
    pub(crate) table: Option<String>,
    /// Whether all of it can be taken.
    pub whole: bool,
    /// Its parts in their order.
    pub pieces: Vec<Piece>,
}

/// A part of a disk.
#[derive(Debug, Clone)]
pub struct Piece {
    /// Its name for an order: a device, or the disk and where the free part begins.
    pub name: String,
    /// In sectors of 512 bytes.
    pub(crate) start: u64,
    /// Its size.
    pub bytes: u64,
    /// Who uses it.
    pub state: State,
    /// Kind and name of what lies on it, for people.
    pub holds: String,
    /// Where the system shows it.
    pub at: Vec<String>,
}

/// Who uses a part of a disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// The system, or something else on this server.
    Used,
    /// Qubefabric.
    Ours,
    /// Nobody at the moment. Something may be stored on it.
    Idle,
    /// Nothing was ever set up here.
    Free,
}

impl State {
    /// The word for programs.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Used => "used",
            Self::Ours => "ours",
            Self::Idle => "idle",
            Self::Free => "free",
        }
    }
}

/// What `lsblk` says about one device.
struct Node {
    path: String,
    kernel: String,
    kind: String,
    bytes: u64,
    read_only: bool,
    model: String,
    solid: bool,
    filesystem: String,
    label: String,
    at: Vec<String>,
    table: Option<String>,
    /// Kind of the partition.
    part: String,
    children: Vec<Self>,
}

impl Node {
    fn read(value: &Value) -> Option<Self> {
        let text = |name: &str| value[name].as_str().unwrap_or_default().trim().to_owned();
        // Earlier versions write numbers as text.
        let number = |name: &str| {
            let text = value[name].as_str().and_then(|text| text.parse().ok());
            value[name].as_u64().or(text)
        };
        let truth = |name: &str| value[name].as_bool().unwrap_or(text(name) == "1");
        let list = |name: &str| value[name].as_array().cloned().unwrap_or_default();
        let at = list("mountpoints");
        Some(Self {
            path: value["path"].as_str()?.to_owned(),
            kernel: text("kname"),
            kind: text("type"),
            bytes: number("size")?,
            read_only: truth("ro"),
            model: text("model"),
            solid: !truth("rota"),
            filesystem: text("fstype"),
            label: text("label"),
            at: at
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect(),
            table: value["pttype"].as_str().map(str::to_owned),
            part: text("parttype"),
            children: list("children").iter().filter_map(Self::read).collect(),
        })
    }

    fn is_part(&self) -> bool {
        self.kind == "part"
    }

    /// Whether anything depends on it. The kernel knows about it even if no other
    /// program does.
    fn is_used(&self) -> bool {
        !self.at.is_empty()
            || self
                .children
                .iter()
                .any(|child| !child.is_part() || child.is_used())
            || is_claimed(&self.path)
    }

    /// Everywhere the system shows it or something on it.
    fn places(&self) -> Vec<String> {
        let below = self.children.iter().flat_map(Self::places);
        let all: BTreeSet<String> = self.at.iter().cloned().chain(below).collect();
        all.into_iter().collect()
    }

    fn holds(&self) -> String {
        match (self.filesystem.as_str(), self.label.as_str()) {
            (kind, "") => kind.to_owned(),
            (kind, label) => format!("{kind} {label:?}"),
        }
    }

    fn start(&self) -> u64 {
        let text = fs::read_to_string(format!("/sys/class/block/{}/start", self.kernel));
        text.ok()
            .and_then(|text| text.trim().parse().ok())
            .unwrap_or(0)
    }

    fn piece(&self, ours: &[String]) -> Piece {
        let state = if ours.contains(&self.path) {
            State::Ours
        } else if self.read_only || self.is_used() {
            State::Used
        } else {
            State::Idle
        };
        Piece {
            name: self.path.clone(),
            start: self.start(),
            bytes: self.bytes,
            state,
            holds: self.holds(),
            at: if state == State::Ours {
                Vec::new()
            } else {
                self.places()
            },
        }
    }

    fn device(&self, ours: &[String]) -> Device {
        let parts: Vec<&Self> = self.children.iter().filter(|one| one.is_part()).collect();
        let mut pieces: Vec<Piece> = parts.iter().map(|part| part.piece(ours)).collect();
        if parts.is_empty() && self.table.is_none() {
            pieces.push(self.piece(ours));
        }
        // Extended partitions of old tables overlap with others.
        let plain = parts
            .iter()
            .all(|one| !["0x5", "0xf", "0x85"].contains(&&*one.part));
        let more = match self.table.as_deref() {
            Some("gpt") => parts.len() < 128,
            Some("dos") => plain && parts.len() < 4,
            _ => false,
        };
        if more && !self.read_only {
            let taken: Vec<(u64, u64)> = pieces
                .iter()
                .map(|piece| (piece.start, piece.bytes / SECTOR))
                .collect();
            let old = self.table.as_deref() == Some("dos");
            for (start, sectors) in gaps(&taken, self.bytes / SECTOR, old) {
                pieces.push(Piece {
                    name: format!("{}@{start}", self.path),
                    start,
                    bytes: sectors * SECTOR,
                    state: State::Free,
                    holds: String::new(),
                    at: Vec::new(),
                });
            }
        }
        pieces.sort_by_key(|piece| piece.start);
        let idle = |piece: &Piece| matches!(piece.state, State::Idle | State::Free);
        Device {
            path: self.path.clone(),
            model: self.model.clone(),
            bytes: self.bytes,
            solid: self.solid,
            joined: self.kind.starts_with("raid"),
            table: self.table.clone(),
            whole: !self.read_only
                && self.bytes >= LEAST
                && pieces.iter().all(idle)
                && !is_claimed(&self.path),
            pieces,
        }
    }
}

/// Whether the kernel keeps others from using it alone, because somebody does.
pub(crate) fn is_claimed(path: &str) -> bool {
    open(
        path,
        OFlags::RDONLY | OFlags::EXCL | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .is_err()
}

/// All disks of this server.
///
/// # Errors
///
/// Fails if the system does not name them.
pub fn devices() -> Result<Vec<Device>, Failure> {
    let ours = Group::read()?.map(|group| group.pieces).unwrap_or_default();
    let ours: Vec<String> = ours.into_iter().map(|piece| piece.path).collect();
    Ok(nodes()?.iter().map(|node| node.device(&ours)).collect())
}

/// Disks, and what was joined from several and is not in use as a whole.
fn nodes() -> Result<Vec<Node>, Failure> {
    let text = run("lsblk", &["--json", "--bytes", "--output", COLUMNS])?;
    let value: Value =
        serde_json::from_str(&text).or_fail(ErrorCode::Unavailable, "cannot read the disks")?;
    let list = value["blockdevices"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let mut all = Vec::new();
    for node in list.iter().filter_map(Node::read) {
        joined(&node, &mut all);
        let shown = match node.kind.as_str() {
            "disk" => !node.kernel.starts_with("zram") && !node.kernel.starts_with("ram"),
            "loop" => !node.read_only && !is_own_file(&node.kernel),
            _ => false,
        };
        if shown {
            all.push(node);
        }
    }
    all.sort_by(|one, other| one.path.cmp(&other.path));
    Ok(all)
}

fn joined(node: &Node, all: &mut Vec<Node>) {
    for child in &node.children {
        joined(child, all);
        let known = all.iter().any(|one| one.path == child.path);
        if child.kind.starts_with("raid") && !known && child.children.is_empty() {
            all.push(Node {
                path: child.path.clone(),
                kernel: child.kernel.clone(),
                kind: child.kind.clone(),
                filesystem: child.filesystem.clone(),
                label: child.label.clone(),
                model: "joined by the system".to_owned(),
                at: child.at.clone(),
                table: child.table.clone(),
                part: String::new(),
                children: Vec::new(),
                ..*child
            });
        }
    }
}

/// Volumes are files that look like disks while they are open.
fn is_own_file(kernel: &str) -> bool {
    let file = fs::read_to_string(format!("/sys/block/{kernel}/loop/backing_file"));
    file.is_ok_and(|file| [DATA, BASE].iter().any(|folder| file.starts_with(folder)))
}

/// Names of the disks on which this folder really lies. Empty if nobody knows.
#[must_use]
pub fn disks_below(folder: &Path) -> BTreeSet<String> {
    let mut all = BTreeSet::new();
    if let Ok(data) = folder.metadata() {
        let device = data.dev();
        let (major, minor) = (rustix::fs::major(device), rustix::fs::minor(device));
        descend(
            Path::new(&format!("/sys/dev/block/{major}:{minor}")),
            &mut all,
        );
    }
    all
}

fn descend(device: &Path, all: &mut BTreeSet<String>) {
    let Ok(device) = device.canonicalize() else {
        return;
    };
    let below = fs::read_dir(device.join("slaves"));
    let below: Vec<PathBuf> = below
        .map(|list| list.flatten().map(|entry| entry.path()).collect())
        .unwrap_or_default();
    for one in &below {
        descend(one, all);
    }
    if below.is_empty() {
        let disk = match device.parent() {
            Some(parent) if device.join("partition").exists() => parent,
            _ => &device,
        };
        all.extend(
            disk.file_name()
                .map(|name| name.to_string_lossy().into_owned()),
        );
    }
}

/// The name of the disk that this device is or lies on.
pub(crate) fn disk_of(path: &str) -> String {
    let name = path.trim_start_matches("/dev/");
    let mut all = BTreeSet::new();
    descend(&Path::new("/sys/class/block").join(name), &mut all);
    all.into_iter().collect::<Vec<_>>().join("+")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_system_says_is_understood() {
        let value = serde_json::json!({
            "path": "/dev/sdz", "kname": "sdz", "type": "disk", "size": "4000787030016",
            "ro": false, "model": " A disk ", "rota": "0", "fstype": null,
            "mountpoints": [null], "pttype": "gpt", "parttype": null, "label": null,
            "children": [{
                "path": "/dev/sdz1", "kname": "sdz1", "type": "part", "size": 1073741824u64,
                "ro": false, "model": null, "rota": false, "fstype": "ext4",
                "mountpoints": ["/", null], "pttype": "gpt", "parttype": "x", "label": "root"
            }]
        });
        let node = Node::read(&value).unwrap();
        assert_eq!((node.bytes, node.solid), (4_000_787_030_016, true));
        assert_eq!((node.model.as_str(), node.at.len()), ("A disk", 0));
        assert_eq!(node.children[0].holds(), "ext4 \"root\"");
        assert_eq!(node.places(), ["/"]);
        assert!(node.is_used());
    }
}
