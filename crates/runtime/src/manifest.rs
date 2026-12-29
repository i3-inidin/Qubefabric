//! The Cube manifest: what a Cube consists of and what it may use.

use qf_types::{Digest, ErrorCode, Failure, OrFail};
use serde::Deserialize;

/// A checked Cube manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    /// The image to run.
    pub image: Digest,
    /// Program and arguments, if the image's own command is not wanted.
    pub command: Option<Vec<String>>,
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
    /// How long an orderly stop may take before it is reported as pending.
    pub stop_timeout_seconds: u32,
    /// Whether the Cube is started again by itself after its program has ended
    /// and after a restart of the server.
    pub restart: bool,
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
    user: Option<String>,
    memory_mib: u64,
    cpu_percent: u64,
    processes: u32,
    #[serde(default)]
    writable: Vec<Writable>,
    #[serde(default)]
    capabilities: Vec<String>,
    #[serde(default)]
    volumes: Vec<serde_json::Value>,
    stop_timeout_seconds: u32,
    #[serde(default = "yes")]
    restart: bool,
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
        match document.label.as_str() {
            "L1" => {}
            // Their stronger separation is missing, so they must not start.
            "L0" | "L2" | "L3" | "L4" => {
                let what = format!("protection label {}", document.label);
                return Err(Failure::not_available_yet(&what));
            }
            _ => return Err(invalid("label must be one of L0 to L4")),
        }
        if !document.volumes.is_empty() {
            return Err(Failure::not_available_yet("volumes"));
        }
        if !document.capabilities.is_empty() {
            return Err(Failure::not_available_yet("additional capabilities"));
        }
        if document.command.as_ref().is_some_and(Vec::is_empty) {
            return Err(invalid("command must not be empty"));
        }
        within("memoryMib", document.memory_mib, 16, 1024 * 1024)?;
        within("cpuPercent", document.cpu_percent, 1, 100_000)?;
        within("processes", document.processes.into(), 1, 32_768)?;
        let seconds = document.stop_timeout_seconds;
        within("stopTimeoutSeconds", seconds.into(), 1, 3_600)?;
        check_writable(&document.writable, document.memory_mib)?;
        Ok(Self {
            image: Digest::parse(&document.image).or_fail(ErrorCode::Invalid, "image")?,
            command: document.command,
            user: document.user,
            memory_mib: document.memory_mib,
            cpu_percent: document.cpu_percent,
            processes: document.processes,
            writable: document.writable,
            stop_timeout_seconds: seconds,
            restart: document.restart,
            source: data.to_vec(),
        })
    }
}

fn check_writable(folders: &[Writable], memory_mib: u64) -> Result<(), Failure> {
    for (index, folder) in folders.iter().enumerate() {
        let path = folder.path.as_str();
        let clean = path.len() > 1
            && path
                .strip_prefix('/')
                .is_some_and(|rest| rest.split('/').all(|part| !matches!(part, "" | "." | "..")));
        if !clean {
            return Err(invalid("writable paths must be absolute and without .."));
        }
        let first = path.split('/').nth(1).unwrap_or_default();
        if matches!(first, "proc" | "sys" | "dev") {
            return Err(invalid("writable paths must not cover /proc, /sys or /dev"));
        }
        if folders[..index].iter().any(|other| other.path == path) {
            return Err(invalid("a writable path is listed twice"));
        }
        // The content lives in memory and counts towards the Cube's limit.
        within("writable sizeMib", folder.size_mib, 1, memory_mib)?;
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
    fn missing_functions_are_named_and_not_ignored() {
        for (name, value) in [
            ("label", serde_json::json!("L3")),
            ("volumes", serde_json::json!(["data"])),
            ("capabilities", serde_json::json!(["CAP_NET_ADMIN"])),
        ] {
            let failure = Manifest::parse(&document(&[(name, value)])).unwrap_err();
            assert!(failure.is_missing_function(), "{name}: {failure}");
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
            ("command", serde_json::json!([])),
        ] {
            let failure = Manifest::parse(&document(&[(name, value.clone())])).unwrap_err();
            assert_eq!(failure.code(), ErrorCode::Invalid, "{name}: {value}");
        }
    }
}
