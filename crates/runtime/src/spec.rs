//! Describes the boundary around a Cube for the container runtime.
//!
//! The program gets its own user numbers, processes, network, host name and
//! file system. It has no special rights, cannot gain any and can only write
//! to the folders and volumes named in the manifest. Nothing here depends on wishes of the
//! image: it only supplies the program, user, folder and environment.

use std::path::Path;

use qf_supply::Defaults;
use qf_types::{ErrorCode, Failure, Id};
use qf_volume::Opened;
use serde_json::{Value, json};

use crate::extension::{Attached, Numbers};
use crate::given::{self, Secret};
use crate::machine::NUMBERS;
use crate::manifest::Manifest;
use crate::settings::PLACE;
use crate::user::User;

const DEFAULT_PATH: &str = "PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";

/// Kernel files that would reveal or change something of the server.
const MASKED: [&str; 10] = [
    "/proc/acpi",
    "/proc/asound",
    "/proc/interrupts",
    "/proc/kcore",
    "/proc/keys",
    "/proc/latency_stats",
    "/proc/sched_debug",
    "/proc/scsi",
    "/proc/timer_list",
    "/proc/timer_stats",
];
const READ_ONLY: [&str; 5] = [
    "/proc/bus",
    "/proc/fs",
    "/proc/irq",
    "/proc/sys",
    "/proc/sysrq-trigger",
];

/// Everything that decides how one run looks.
pub(crate) struct Plan<'a> {
    pub(crate) name: &'a Id,
    pub(crate) instance: &'a str,
    pub(crate) manifest: &'a Manifest,
    pub(crate) volumes: &'a [Opened],
    /// Folder with settings that the server writes for the program.
    pub(crate) settings: Option<&'a Path>,
    pub(crate) secrets: &'a [Secret],
    /// Folder with a file for each secret.
    pub(crate) secrets_folder: Option<&'a Path>,
    pub(crate) defaults: &'a Defaults,
    pub(crate) user: User,
    pub(crate) numbers: Numbers,
    /// Volumes of the Cube it belongs to, if it is an extension.
    pub(crate) attached: Option<&'a Attached>,
    /// The device with which the processor helps virtual machines.
    pub(crate) device: Option<&'a Path>,
}

/// Builds the runtime configuration (`config.json`).
pub(crate) fn describe(plan: &Plan<'_>) -> Result<Value, Failure> {
    let command = plan.manifest.command.as_ref();
    let command = command.unwrap_or(&plan.defaults.command);
    if command.is_empty() {
        return Err(Failure::new(
            ErrorCode::Invalid,
            "the image names no command, add one to the Cube manifest",
        ));
    }
    let folder = match plan.defaults.directory.as_str() {
        "" => "/",
        folder => folder,
    };
    let none: [&str; 0] = [];
    let (users, groups) = plan.numbers.lists();
    let label = plan.manifest.label;
    let memory = (plan.manifest.memory_mib + label.own_memory()) * 1024 * 1024;
    Ok(json!({
        "ociVersion": "1.0.2",
        "hostname": plan.name.as_str(),
        "root": { "path": "root", "readonly": true },
        "process": {
            "user": { "uid": plan.user.user, "gid": plan.user.group },
            "args": command,
            "env": environment(plan),
            "cwd": folder,
            "noNewPrivileges": true,
            "capabilities": {
                "bounding": none, "effective": none, "inheritable": none,
                "permitted": none, "ambient": none
            },
            "rlimits": [
                { "type": "RLIMIT_CORE", "soft": 0, "hard": 0 },
                { "type": "RLIMIT_NOFILE", "soft": 1024, "hard": 65536 }
            ]
        },
        "mounts": mounts(plan),
        "linux": {
            "namespaces": [
                { "type": "user" }, { "type": "pid" }, { "type": "network" }, { "type": "ipc" },
                { "type": "uts" }, { "type": "mount" }, { "type": "cgroup" }
            ],
            "uidMappings": users,
            "gidMappings": groups,
            "cgroupsPath": cgroup(plan.instance),
            "resources": {
                "devices": devices(plan),
                // Memory and swap together: no additional swap space.
                "memory": { "limit": memory, "swap": memory },
                "cpu": { "period": 100_000, "quota": plan.manifest.cpu_percent * 1000 },
                "pids": { "limit": label.threads(plan.manifest.processes) }
            },
            "seccomp": crate::seccomp::filter(),
            "maskedPaths": MASKED,
            "readonlyPaths": READ_ONLY
        }
    }))
}

/// A Cube uses no devices. Only a virtual machine gets the one it needs.
fn devices(plan: &Plan<'_>) -> Vec<Value> {
    let mut devices = vec![json!({ "allow": false, "access": "rwm" })];
    if plan.device.is_some() {
        let (major, minor) = NUMBERS;
        devices.push(json!({
            "allow": true, "type": "c", "major": major, "minor": minor, "access": "rw"
        }));
    }
    devices
}

/// Variables of the image, replaced and extended by those of the manifest.
fn environment(plan: &Plan<'_>) -> Vec<String> {
    let own = plan.manifest.environment.iter();
    let own = own.map(|(name, value)| (name.as_str(), value.as_str()));
    let secrets = plan.secrets.iter();
    let secrets = secrets.filter_map(|one| Some((one.variable.as_deref()?, one.value.as_str())));
    let mut entries = plan.defaults.environment.clone();
    for (name, value) in own.chain(secrets) {
        let is_same = |entry: &String| entry.split('=').next() == Some(name);
        entries.retain(|entry| !is_same(entry));
        entries.push(format!("{name}={value}"));
    }
    if !entries.iter().any(|entry| entry.starts_with("PATH=")) {
        entries.push(DEFAULT_PATH.to_owned());
    }
    entries
}

/// Path of a run's resource group below `/sys/fs/cgroup`.
pub(crate) fn cgroup(instance: &str) -> String {
    format!("/qubefabric-prototype/{instance}")
}

fn mounts(plan: &Plan<'_>) -> Vec<Value> {
    let memory = |target: &str, options: &[&str], size: String| {
        let mut options: Vec<String> = options.iter().map(|&text| text.to_owned()).collect();
        options.push(size);
        json!({ "destination": target, "type": "tmpfs", "source": "tmpfs", "options": options })
    };
    let closed = ["nosuid", "nodev", "noexec", "mode=1777"];
    let mut mounts = vec![
        json!({
            "destination": "/proc", "type": "proc", "source": "proc",
            "options": ["nosuid", "nodev", "noexec"]
        }),
        memory(
            "/dev",
            &["nosuid", "noexec", "strictatime", "mode=755"],
            "size=64k".to_owned(),
        ),
        json!({
            "destination": "/dev/pts", "type": "devpts", "source": "devpts",
            "options": ["nosuid", "noexec", "newinstance", "ptmxmode=0666", "mode=0620"]
        }),
        memory("/dev/shm", &closed, "size=16m".to_owned()),
    ];
    mounts.extend(
        plan.manifest
            .writable
            .iter()
            .map(|folder| memory(&folder.path, &closed, format!("size={}m", folder.size_mib))),
    );
    mounts.extend(plan.volumes.iter().map(|volume| {
        json!({
            "destination": volume.path, "type": "bind", "source": volume.source,
            "options": ["bind", "rw", "nosuid", "nodev", "noexec"]
        })
    }));
    let attached = plan.attached.iter().flat_map(|one| &one.volumes);
    mounts.extend(attached.map(|(volume, writable)| {
        let access = if *writable { "rw" } else { "ro" };
        json!({
            "destination": volume.path, "type": "bind", "source": volume.source,
            "options": ["bind", access, "nosuid", "nodev", "noexec"]
        })
    }));
    mounts.extend(plan.device.map(|device| {
        json!({
            "destination": "/dev/kvm", "type": "bind", "source": device,
            "options": ["bind", "rw", "nosuid", "noexec"]
        })
    }));
    // Last, so that nothing else can cover them.
    let folders = [(PLACE, plan.settings), (given::PLACE, plan.secrets_folder)];
    mounts.extend(folders.into_iter().filter_map(|(place, folder)| {
        Some(json!({
            "destination": place, "type": "bind", "source": folder?,
            "options": ["bind", "ro", "nosuid", "nodev", "noexec"]
        }))
    }));
    mounts
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::label::Label;
    use qf_types::Digest;

    fn describe_with(command: Option<Vec<String>>) -> Result<Value, Failure> {
        describe_as(Label::L1, command)
    }

    fn describe_as(label: Label, command: Option<Vec<String>>) -> Result<Value, Failure> {
        let manifest = Manifest {
            label,
            image: Digest::from_sha256([0; 32]),
            command,
            environment: BTreeMap::from([("MODE".to_owned(), "own".to_owned())]),
            secrets: Vec::new(),
            files: Vec::new(),
            machine: None,
            user: None,
            memory_mib: 64,
            cpu_percent: 50,
            processes: 32,
            disk_mib_per_second: None,
            network_mbit_per_second: None,
            output_mib: None,
            writable: vec![crate::manifest::Writable {
                path: "/tmp".to_owned(),
                size_mib: 8,
            }],
            stop_timeout_seconds: 10,
            restart: true,
            health: None,
            schedule: None,
            needs: Vec::new(),
            extends: None,
            volumes: Vec::new(),
            source: Vec::new(),
        };
        describe(&Plan {
            name: &Id::parse("web").unwrap(),
            instance: "web-1",
            volumes: &[],
            settings: None,
            secrets: &[],
            secrets_folder: None,
            manifest: &manifest,
            defaults: &Defaults {
                environment: vec!["MODE=image".to_owned(), "MODERN=1".to_owned()],
                ..Defaults::default()
            },
            user: User {
                user: 101,
                group: 101,
            },
            numbers: Numbers::new(1_000_000),
            attached: None,
            device: None,
        })
    }

    #[test]
    fn the_boundary_is_complete() {
        let spec = describe_with(Some(vec!["/run".to_owned()])).unwrap();
        assert_eq!(spec["root"]["readonly"], true);
        assert_eq!(spec["process"]["noNewPrivileges"], true);
        for set in [
            "bounding",
            "effective",
            "inheritable",
            "permitted",
            "ambient",
        ] {
            assert_eq!(spec["process"]["capabilities"][set], json!([]), "{set}");
        }
        assert_eq!(spec["linux"]["namespaces"].as_array().unwrap().len(), 7);
        assert_eq!(spec["linux"]["uidMappings"][0]["hostID"], 1_000_000);
        assert_eq!(
            spec["linux"]["resources"]["memory"]["swap"],
            64 * 1024 * 1024
        );
        assert_eq!(spec["linux"]["resources"]["cpu"]["quota"], 50_000);
    }

    #[test]
    fn a_kernel_of_its_own_gets_room_in_addition() {
        let limits = |label| {
            let spec = describe_as(label, Some(vec!["/run".to_owned()])).unwrap();
            let limits = &spec["linux"]["resources"];
            (
                limits["memory"]["limit"].clone(),
                limits["pids"]["limit"].clone(),
            )
        };
        assert_eq!(limits(Label::L1), (json!(64 << 20), json!(32)));
        assert_eq!(limits(Label::L2), (json!(128 << 20), json!(384)));
    }

    #[test]
    fn only_listed_folders_are_writable_and_nothing_comes_from_the_server() {
        let spec = describe_with(Some(vec!["/run".to_owned()])).unwrap();
        let mounts = spec["mounts"].as_array().unwrap();
        assert!(mounts.iter().any(|mount| mount["destination"] == "/tmp"));
        assert!(mounts.iter().all(|mount| mount["type"] != "bind"));
    }

    #[test]
    fn variables_of_the_manifest_replace_those_of_the_image() {
        let spec = describe_with(Some(vec!["/run".to_owned()])).unwrap();
        let expected = json!(["MODERN=1", "MODE=own", DEFAULT_PATH]);
        assert_eq!(spec["process"]["env"], expected);
    }

    #[test]
    fn without_a_command_there_is_no_start() {
        assert!(describe_with(None).is_err());
    }
}
