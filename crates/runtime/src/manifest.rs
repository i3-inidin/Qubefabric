//! The Cube manifest: what a Cube consists of and what it may use.

use std::collections::BTreeMap;

use qf_types::{Digest, ErrorCode, Failure, Id, OrFail};
use qf_volume::Spec;
use serde::Deserialize;

use crate::given::{self, Use};
use crate::label::Label;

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
    /// User of the program, if not the one named by the image. A name or number
    /// from the image, optionally with `:group`.
    pub user: Option<String>,
    /// Memory limit in MiB.
    pub memory_mib: u64,
    /// Processor time in percent of one core.
    pub cpu_percent: u64,
    /// Highest number of processes and threads.
    pub processes: u32,
    /// Folders the Cube may write to. Their content is lost when it ends.
    pub writable: Vec<Writable>,
    /// Folders whose content is kept, encrypted.
    pub volumes: Vec<Spec>,
    /// How long an orderly stop may take before it is reported as pending.
    pub stop_timeout_seconds: u32,
    /// Whether the Cube is started again by itself after its program has ended
    /// and after a restart of the server.
    pub restart: bool,
    /// Cubes this one cannot work without. They are started before it and
    /// stopped after it.
    pub needs: Vec<Id>,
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
    user: Option<String>,
    memory_mib: u64,
    cpu_percent: u64,
    processes: u32,
    #[serde(default)]
    writable: Vec<Writable>,
    #[serde(default)]
    capabilities: Vec<String>,
    #[serde(default)]
    volumes: Vec<Spec>,
    stop_timeout_seconds: u32,
    #[serde(default = "yes")]
    restart: bool,
    #[serde(default)]
    needs: Vec<String>,
}

const fn yes() -> bool {
    true
}

impl Manifest {
    /// Reads and checks a manifest.
    ///
    /// # Errors
    ///
    /// `Invalid` for wrong content, `Unavailable` for a function that does not
    /// exist yet. A manifest is never accepted in part.
    pub fn parse(data: &[u8]) -> Result<Self, Failure> {
        let document: Document =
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
            user: document.user,
            memory_mib: document.memory_mib,
            cpu_percent: document.cpu_percent,
            processes: document.processes,
            writable: document.writable,
            volumes: document.volumes,
            stop_timeout_seconds: seconds,
            restart: document.restart,
            needs: needs.or_fail(ErrorCode::Invalid, "name of a needed Cube")?,
            source: data.to_vec(),
        })
    }
}

fn check_paths(document: &Document) -> Result<(), Failure> {
    let writable = document.writable.iter().map(|folder| folder.path.as_str());
    let volumes = document.volumes.iter().map(|volume| volume.path.as_str());
    let paths: Vec<&str> = writable.chain(volumes).collect();
    for (index, path) in paths.iter().enumerate() {
        let clean = path.len() > 1
            && path
                .strip_prefix('/')
                .is_some_and(|rest| rest.split('/').all(|part| !matches!(part, "" | "." | "..")));
        if !clean {
            return Err(invalid("paths of folders must be absolute and without .."));
        }
        let first = path.split('/').nth(1).unwrap_or_default();
        if matches!(first, "proc" | "sys" | "dev") {
            return Err(invalid("folders must not cover /proc, /sys or /dev"));
        }
        // One of them would hide the other one.
        let covers = |one: &str, other: &str| {
            let rest = other.strip_prefix(one);
            rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        };
        if paths[..index]
            .iter()
            .any(|other| covers(path, other) || covers(other, path))
        {
            return Err(invalid(
                "a folder lies inside another one or is listed twice",
            ));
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
            ("environment", serde_json::json!({ "PORT": 80 })),
            ("environment", serde_json::json!({ "A=B": "c" })),
            ("secrets", serde_json::json!(["password"])),
        ] {
            let failure = Manifest::parse(&document(&[(name, value.clone())])).unwrap_err();
            assert_eq!(failure.code(), ErrorCode::Invalid, "{name}: {value}");
        }
    }
}
