//! The Cube manifest: what a Cube consists of and what it may use.

use std::collections::BTreeMap;

use qf_types::{Digest, ErrorCode, Failure, Id, OrFail};
use qf_volume::Spec;
use serde::Deserialize;

use crate::extension::Extends;
use crate::files::{self, Given};
use crate::given::{self, Use};
use crate::health::Check;
use crate::label::Label;
use crate::machine::Machine;
use crate::schedule::Schedule;

/// A checked Cube manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    /// How much protection its data needs.
    pub label: Label,
    /// The image to run.
    pub image: Digest,
    /// Program and arguments, if the image's own command is not wanted.
    pub command: Option<Vec<String>>,
    /// Variables for the program. They replace those of the image.
    pub environment: BTreeMap<String, String>,
    /// Secrets for the program. Only their names are written here.
    pub secrets: Vec<Use>,
    /// Files that the Cube gets in addition to those of the image.
    pub files: Vec<Given>,
    /// The virtual machine that is its program, if it is one.
    pub machine: Option<Machine>,
    /// User of the program, if not the one named by the image. A name or number
    /// from the image, optionally with `:group`.
    pub user: Option<String>,
    /// Memory limit in MiB.
    pub memory_mib: u64,
    /// Processor time in percent of one core.
    pub cpu_percent: u64,
    /// Highest number of processes and threads.
    pub processes: u32,
    /// Most MiB per second that it may read from the disk, and the same again that
    /// it may write. Without a number there is no limit.
    pub disk_mib_per_second: Option<u32>,
    /// Most Mbit per second that it may receive, and the same again that it may
    /// send. Without a number there is no limit.
    pub network_mbit_per_second: Option<u32>,
    /// How much of its latest output is kept, in MiB.
    pub output_mib: Option<u32>,
    /// Folders the Cube may write to. Their content is lost when it ends.
    pub writable: Vec<Writable>,
    /// Folders whose content is kept, encrypted.
    pub volumes: Vec<Spec>,
    /// How long an orderly stop may take before it is reported as pending.
    pub stop_timeout_seconds: u32,
    /// Whether the Cube is started again by itself after its program has ended
    /// and after a restart of the server.
    pub restart: bool,
    /// How to find out whether it does its job.
    pub health: Option<Check>,
    /// When it runs, if not always.
    pub schedule: Option<Schedule>,
    /// Cubes this one cannot work without. They are started before it and
    /// stopped after it.
    pub needs: Vec<Id>,
    /// The Cube it belongs to, if it is an extension. This one is in `needs` as well.
    pub extends: Option<Extends>,
    /// The manifest as written.
    pub source: Vec<u8>,
}

/// A temporary writable folder.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Writable {
    /// Absolute path inside the Cube.
    pub path: String,
    /// Size limit in MiB.
    pub size_mib: u64,
}

/// The manifest as written. Unknown fields are refused, so that a typing error
/// in a protective setting cannot go unnoticed.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Document {
    version: u32,
    image: String,
    label: String,
    #[serde(default)]
    command: Option<Vec<String>>,
    #[serde(default)]
    environment: BTreeMap<String, String>,
    #[serde(default)]
    secrets: Vec<Use>,
    #[serde(default)]
    files: Vec<Given>,
    #[serde(default)]
    machine: Option<Machine>,
    #[serde(default)]
    user: Option<String>,
    memory_mib: u64,
    cpu_percent: u64,
    processes: u32,
    #[serde(default)]
    disk_mib_per_second: Option<u32>,
    #[serde(default)]
    network_mbit_per_second: Option<u32>,
    #[serde(default)]
    output_mib: Option<u32>,
    #[serde(default)]
    writable: Vec<Writable>,
    #[serde(default)]
    capabilities: Vec<String>,
    #[serde(default)]
    volumes: Vec<Spec>,
    stop_timeout_seconds: u32,
    #[serde(default)]
    restart: Option<bool>,
    #[serde(default)]
    health: Option<Check>,
    #[serde(default)]
    schedule: Option<Schedule>,
    #[serde(default)]
    needs: Vec<String>,
    #[serde(default)]
    extends: Option<Extends>,
}

impl Document {
    /// Whether it starts again by itself. With a schedule, its times decide.
    fn starts_again(&self) -> Result<bool, Failure> {
        if self.schedule.is_some() && self.restart == Some(true) {
            let text = "a Cube with a schedule ends after each run, so restart must be false";
            return Err(invalid(text));
        }
        Ok(self.restart.unwrap_or(self.schedule.is_none()))
    }

    /// What is new in comparison with the image: files, health and schedule.
    fn check_additions(&self, restart: bool) -> Result<(), String> {
        files::check(&self.files)?;
        if let Some(health) = &self.health {
            health.check(restart)?;
        }
        if let Some(schedule) = &self.schedule {
            schedule.check()?;
        }
        Ok(())
    }

    /// An extension cannot work without the Cube it belongs to.
    fn add_owner(&mut self) -> Result<(), String> {
        let Some(extends) = &self.extends else {
            return Ok(());
        };
        let owner = extends.check()?;
        if !self.volumes.is_empty() {
            return Err("an extension has no volumes of its own".to_owned());
        }
        if !self.needs.iter().any(|name| name == owner.as_str()) {
            self.needs.push(owner.as_str().to_owned());
        }
        Ok(())
    }

    /// Turns a virtual machine into what every other Cube consists of.
    fn add_machine(&mut self, label: Label) -> Result<(), String> {
        let Some(machine) = &self.machine else {
            return Ok(());
        };
        if label != Label::L1 {
            let text = "a virtual machine has a kernel of its own already, so its label is L1";
            return Err(text.to_owned());
        }
        if self.command.is_some() {
            return Err("a virtual machine needs no command".to_owned());
        }
        if self.processes < 64 {
            return Err("a virtual machine needs 64 processes or more".to_owned());
        }
        let writable = self.writable.iter().map(|folder| folder.path.as_str());
        let volumes = self.volumes.iter().map(|volume| volume.path.as_str());
        let folders: Vec<&str> = writable.chain(volumes).collect();
        machine.check(self.memory_mib, &folders)?;
        self.command = Some(machine.command());
        self.files.extend(machine.files());
        self.writable.push(Machine::place());
        Ok(())
    }
}

impl Manifest {
    /// Reads and checks a manifest.
    ///
    /// # Errors
    ///
    /// `Invalid` for wrong content, `Unavailable` for a function that does not
    /// exist yet. A manifest is never accepted in part.
    pub fn parse(data: &[u8]) -> Result<Self, Failure> {
        let mut document: Document =
            serde_json::from_slice(data).or_fail(ErrorCode::Invalid, "Cube manifest")?;
        if document.version != 1 {
            return Err(invalid("version must be 1"));
        }
        let label = match document.label.as_str() {
            "L1" => Label::L1,
            "L2" => Label::L2,
            // Their stronger separation is missing, so they must not start.
            "L0" | "L3" | "L4" => {
                let what = format!("protection label {}", document.label);
                return Err(Failure::not_available_yet(&what));
            }
            _ => return Err(invalid("label must be one of L0 to L4")),
        };
        if !document.capabilities.is_empty() {
            return Err(Failure::not_available_yet("additional capabilities"));
        }
        if document.command.as_ref().is_some_and(Vec::is_empty) {
            return Err(invalid("command must not be empty"));
        }
        given::check(&document.environment, &document.secrets).map_err(|text| invalid(&text))?;
        within("memoryMib", document.memory_mib, 16, 1024 * 1024)?;
        within("cpuPercent", document.cpu_percent, 1, 100_000)?;
        within("processes", document.processes.into(), 1, 32_768)?;
        let seconds = document.stop_timeout_seconds;
        within("stopTimeoutSeconds", seconds.into(), 1, 3_600)?;
        for (name, limit) in [
            ("diskMibPerSecond", document.disk_mib_per_second),
            ("networkMbitPerSecond", document.network_mbit_per_second),
        ] {
            within(name, limit.unwrap_or(1).into(), 1, 1_000_000)?;
        }
        within(
            "outputMib",
            document.output_mib.unwrap_or(2).into(),
            2,
            10_240,
        )?;
        document
            .add_machine(label)
            .and_then(|()| document.add_owner())
            .map_err(|text| invalid(&text))?;
        let restart = document.starts_again()?;
        document
            .check_additions(restart)
            .map_err(|text| invalid(&text))?;
        check_paths(&document)?;
        for folder in &document.writable {
            // The content lives in memory and counts towards the Cube's limit.
            within("writable sizeMib", folder.size_mib, 1, document.memory_mib)?;
        }
        for (index, volume) in document.volumes.iter().enumerate() {
            Id::parse(&volume.name).or_fail(ErrorCode::Invalid, "volume name")?;
            if document.volumes[..index]
                .iter()
                .any(|other| other.name == volume.name)
            {
                return Err(invalid("a volume is listed twice"));
            }
            // The encryption needs 16 MiB for itself.
            within("volume sizeMib", volume.size_mib, 64, 16 * 1024 * 1024)?;
        }
        let needs = document.needs.iter().map(|name| Id::parse(name));
        let needs: Result<Vec<Id>, _> = needs.collect();
        Ok(Self {
            label,
            image: Digest::parse(&document.image).or_fail(ErrorCode::Invalid, "image")?,
            command: document.command,
            environment: document.environment,
            secrets: document.secrets,
            files: document.files,
            machine: document.machine,
            user: document.user,
            memory_mib: document.memory_mib,
            cpu_percent: document.cpu_percent,
            processes: document.processes,
            disk_mib_per_second: document.disk_mib_per_second,
            network_mbit_per_second: document.network_mbit_per_second,
            output_mib: document.output_mib,
            writable: document.writable,
            volumes: document.volumes,
            stop_timeout_seconds: seconds,
            restart,
            health: document.health,
            schedule: document.schedule,
            needs: needs.or_fail(ErrorCode::Invalid, "name of a needed Cube")?,
            extends: document.extends,
            source: data.to_vec(),
        })
    }
}

fn check_paths(document: &Document) -> Result<(), Failure> {
    let writable = document.writable.iter().map(|folder| folder.path.as_str());
    let volumes = document.volumes.iter().map(|volume| volume.path.as_str());
    let files = document.files.iter().map(|file| file.path.as_str());
    let shared = document.extends.iter().flat_map(|one| &one.volumes);
    let shared = shared.map(|one| one.path.as_str());
    let paths: Vec<&str> = writable.chain(volumes).chain(files).chain(shared).collect();
    for (index, path) in paths.iter().enumerate() {
        let clean = path.len() > 1
            && path
                .strip_prefix('/')
                .is_some_and(|rest| rest.split('/').all(|part| !matches!(part, "" | "." | "..")));
        if !clean {
            return Err(invalid("paths must be absolute and without .."));
        }
        let first = path.split('/').nth(1).unwrap_or_default();
        if matches!(first, "proc" | "sys" | "dev") {
            return Err(invalid("nothing can be put into /proc, /sys or /dev"));
        }
        // One of them would hide the other one.
        let covers = |one: &str, other: &str| {
            let rest = other.strip_prefix(one);
            rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        };
        let mut before = paths[..index].iter();
        if let Some(other) = before.find(|other| covers(path, other) || covers(other, path)) {
            let text = format!("{path} and {other} cannot be used together, one hides the other");
            return Err(invalid(&text));
        }
    }
    Ok(())
}

fn within(name: &str, value: u64, low: u64, high: u64) -> Result<(), Failure> {
    if (low..=high).contains(&value) {
        return Ok(());
    }
    Err(invalid(&format!("{name} must be between {low} and {high}")))
}

fn invalid(text: &str) -> Failure {
    Failure::new(ErrorCode::Invalid, format!("Cube manifest: {text}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn document(changes: &[(&str, serde_json::Value)]) -> Vec<u8> {
        let mut value = serde_json::json!({
            "version": 1,
            "image": format!("sha256:{}", "a".repeat(64)),
            "label": "L1",
            "memoryMib": 64,
            "cpuPercent": 50,
            "processes": 32,
            "stopTimeoutSeconds": 10,
        });
        for (name, change) in changes {
            value[*name] = change.clone();
        }
        serde_json::to_vec(&value).unwrap()
    }

    #[test]
    fn a_complete_manifest_is_accepted() {
        let writable = serde_json::json!([{ "path": "/tmp", "sizeMib": 8 }]);
        let manifest = Manifest::parse(&document(&[("writable", writable)])).unwrap();
        assert_eq!(manifest.memory_mib, 64);
        assert_eq!(manifest.writable[0].path, "/tmp");
        assert!(manifest.restart);
        let once = Manifest::parse(&document(&[("restart", false.into())])).unwrap();
        assert!(!once.restart);
        assert_eq!(Manifest::parse(&once.source).unwrap(), once);
    }

    #[test]
    fn labels_with_a_boundary_are_accepted() {
        for (name, label) in [("L1", Label::L1), ("L2", Label::L2)] {
            let manifest = Manifest::parse(&document(&[("label", name.into())])).unwrap();
            assert_eq!(manifest.label, label);
            assert_eq!(label.to_string(), name);
        }
    }

    #[test]
    fn missing_functions_are_named_and_not_ignored() {
        for (name, value) in [
            ("label", serde_json::json!("L3")),
            ("capabilities", serde_json::json!(["CAP_NET_ADMIN"])),
        ] {
            let failure = Manifest::parse(&document(&[(name, value)])).unwrap_err();
            assert!(failure.is_missing_function(), "{name}: {failure}");
        }
    }

    fn volumes(name: &str, path: &str, size: u64) -> serde_json::Value {
        serde_json::json!([{ "name": name, "path": path, "sizeMib": size }])
    }

    #[test]
    fn folders_never_cover_each_other() {
        let writable = |path: &str| serde_json::json!([{ "path": path, "sizeMib": 8 }]);
        let volume = volumes("data", "/var/lib/data", 64);
        let both = |path| document(&[("volumes", volume.clone()), ("writable", writable(path))]);
        assert!(Manifest::parse(&both("/var/lib/data-2")).is_ok());
        for path in ["/var/lib/data", "/var/lib/data/tmp", "/var"] {
            assert!(Manifest::parse(&both(path)).is_err(), "{path}");
        }
    }

    #[test]
    fn a_schedule_decides_about_the_next_start() {
        let schedule = ("schedule", serde_json::json!({ "everyMinutes": 5 }));
        let manifest = Manifest::parse(&document(std::slice::from_ref(&schedule))).unwrap();
        assert!(!manifest.restart);
        assert!(Manifest::parse(&document(&[schedule, ("restart", true.into())])).is_err());
    }

    #[test]
    fn files_never_lie_in_a_folder_that_hides_them() {
        let file = |path: &str| serde_json::json!([{ "path": path, "content": "x" }]);
        let volume = volumes("data", "/srv", 64);
        let both = |path| document(&[("volumes", volume.clone()), ("files", file(path))]);
        assert!(Manifest::parse(&both("/etc/app.conf")).is_ok());
        for path in ["/srv/app.conf", "/srv", "/proc/x", "etc/app.conf"] {
            assert!(Manifest::parse(&both(path)).is_err(), "{path}");
        }
    }

    #[test]
    fn wrong_and_unknown_values_are_refused() {
        let writable = |path: &str| serde_json::json!([{ "path": path, "sizeMib": 8 }]);
        for (name, value) in [
            ("version", serde_json::json!(2)),
            ("image", serde_json::json!("nginx:latest")),
            ("label", serde_json::json!("none")),
            ("memoryMib", serde_json::json!(0)),
            ("processes", serde_json::json!(-1)),
            ("stopTimeoutSeconds", serde_json::json!(0)),
            ("memoryMiB", serde_json::json!(64)),
            ("writable", writable("/")),
            ("writable", writable("/tmp/../etc")),
            ("writable", writable("/proc/sys")),
            ("writable", writable("tmp")),
            ("volumes", volumes("data", "/data", 63)),
            ("volumes", volumes("../data", "/data", 64)),
            ("volumes", volumes("data", "/sys/data", 64)),
            ("volumes", serde_json::json!(["data"])),
            ("command", serde_json::json!([])),
            ("health", serde_json::json!({ "path": "/" })),
            ("schedule", serde_json::json!({})),
            ("diskMibPerSecond", serde_json::json!(0)),
            ("environment", serde_json::json!({ "PORT": 80 })),
            ("environment", serde_json::json!({ "A=B": "c" })),
            ("secrets", serde_json::json!(["password"])),
        ] {
            let failure = Manifest::parse(&document(&[(name, value.clone())])).unwrap_err();
            assert_eq!(failure.code(), ErrorCode::Invalid, "{name}: {value}");
        }
    }
    #[test]
    fn an_extension_needs_the_cube_it_belongs_to() {
        let shared = serde_json::json!([{ "name": "files", "path": "/scan" }]);
        let extends = serde_json::json!({ "cube": "shop", "volumes": shared });
        let manifest = Manifest::parse(&document(&[("extends", extends.clone())])).unwrap();
        assert_eq!(manifest.needs, [Id::parse("shop").unwrap()]);
        let own = serde_json::json!([{ "name": "own", "path": "/own", "sizeMib": 64 }]);
        assert!(Manifest::parse(&document(&[("extends", extends), ("volumes", own)])).is_err());
    }
}
