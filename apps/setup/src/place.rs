//! What an installation consists of, and how to tell it from anything else.

use std::fs;
use std::path::Path;

use qf_service::{DATA, RUN, is_own};

/// Folder with all programs.
pub const PROGRAMS: &str = "/opt/qubefabric-prototype";
/// First file of an installation and last one of a removal. As long as it
/// exists, the folder belongs to Qubefabric.
pub const MARK: &str = "/opt/qubefabric-prototype/installed-by-qf-setup";

/// Resource groups of the Cubes.
pub const GROUPS: &str = "/sys/fs/cgroup/qubefabric-prototype";

/// Every program of the server.
pub const NAMES: [&str; 15] = [
    "qf",
    "qf-api",
    "qf-audit",
    "qf-certificates",
    "qf-endpoint",
    "qf-gateway",
    "qf-host",
    "qf-images",
    "qf-issuer",
    "qf-keys",
    "qf-local",
    "qf-runtime",
    "qf-setup",
    "qf-sign-image",
    "qf-web",
];

/// Links that make programs available without their folder.
pub const LINKS: [(&str, &str); 2] = [
    ("/usr/local/bin/qf", "/opt/qubefabric-prototype/current/qf"),
    (
        "/usr/local/sbin/qf-setup",
        "/opt/qubefabric-prototype/current/qf-setup",
    ),
];

/// Name of the only service that the system starts.
pub const UNIT: &str = "qubefabric-prototype.service";
/// Its description for the system.
pub const UNIT_FILE: &str = "/etc/systemd/system/qubefabric-prototype.service";
/// Other places where a service of the same name could come from.
const UNIT_FOLDERS: [&str; 4] = [
    "/etc/systemd/system",
    "/run/systemd/system",
    "/usr/local/lib/systemd/system",
    "/usr/lib/systemd/system",
];

/// First line of the unit file. It tells the own one from any other.
const UNIT_MARK: &str = "# Installed by qf-setup of Qubefabric. Remove it with: qf-setup remove";
/// `KillMode=process`: Cubes continue when the service ends. `ExecStop` only acts
/// when the whole server shuts down. Every Cube then gets the time its manifest
/// names, which is an hour at most.
const UNIT_TEXT: &str = "\
[Unit]
Description=Qubefabric prototype
After=local-fs.target network.target

[Service]
ExecStart=/opt/qubefabric-prototype/current/qf-host
ExecStop=/opt/qubefabric-prototype/current/qf-runtime shutdown
TimeoutStopSec=3700
KillMode=process
Restart=always
RestartSec=1

[Install]
WantedBy=multi-user.target
";

/// Tells `qf-host` not to use the security chip.
const WITHOUT_CHIP: &str = "--without-chip";

/// The unit file. Without a chip, `qf-host` does not touch the one that may
/// still be there.
pub fn unit(chip: bool) -> String {
    let start = "ExecStart=/opt/qubefabric-prototype/current/qf-host";
    let text = if chip {
        UNIT_TEXT.to_owned()
    } else {
        UNIT_TEXT.replace(start, &format!("{start} {WITHOUT_CHIP}"))
    };
    format!("{UNIT_MARK}\n{text}")
}

/// Whether the installation uses the security chip.
pub fn relies_on_chip() -> bool {
    !fs::read_to_string(UNIT_FILE).is_ok_and(|text| text.contains(WITHOUT_CHIP))
}

/// Whether the unit file is the one from this program.
pub fn is_own_unit() -> bool {
    fs::read_to_string(UNIT_FILE).is_ok_and(|text| text.lines().next() == Some(UNIT_MARK))
}

/// Whether a link leads to the program of this installation.
pub fn is_own_link(link: &str, target: &str) -> bool {
    fs::read_link(link).is_ok_and(|found| found == Path::new(target))
}

/// Whether there is an installation, complete or not.
pub fn is_installed() -> bool {
    exists(MARK)
}

/// Whether there is anything that a removal has to care about.
pub fn has_rest() -> bool {
    is_installed() || is_own_unit() || [DATA, RUN].iter().any(|path| is_own(Path::new(path)))
}

/// Things that do not belong to Qubefabric but lie in its places.
pub fn foreign() -> Vec<String> {
    let mut found = Vec::new();
    for place in [PROGRAMS, GROUPS] {
        if exists(place) && !is_installed() {
            found.push(place.to_owned());
        }
    }
    for folder in [DATA, RUN] {
        if exists(folder) && !is_own(Path::new(folder)) {
            found.push(folder.to_owned());
        }
    }
    for (link, target) in LINKS {
        if exists(link) && !is_own_link(link, target) {
            found.push(link.to_owned());
        }
    }
    for folder in UNIT_FOLDERS {
        let file = format!("{folder}/{UNIT}");
        if exists(&file) && !(file == UNIT_FILE && is_own_unit()) {
            found.push(file);
        }
    }
    found
}

/// Whether there is anything, even a link that leads nowhere.
pub fn exists(path: &str) -> bool {
    Path::new(path).symlink_metadata().is_ok()
}
