//! A Cube whose program is a virtual machine with an operating system of its own.
//!
//! The program is QEMU from an ordinary image. It has the rights of every other
//! program in a Cube, and one more: to use the virtualization of the processor. So the
//! same rules apply to its connections, volumes, limits and backups.

mod console;
mod picture;

use std::fs::{DirBuilder, remove_file};
use std::io::ErrorKind;
use std::os::unix::fs::{DirBuilderExt, chown};
use std::path::{Path, PathBuf};

use qf_crypto::digest;
use qf_types::{ErrorCode, Failure, Id, OrFail};
use rustix::fs::{CWD, FileType, Mode, makedev, mknodat};
use serde::Deserialize;

use crate::files::Given;
use crate::manifest::Writable;

pub use console::{press, screen};
pub use picture::Changes;

/// Prepares everything and runs QEMU.
const SCRIPT: &str = include_str!("start.sh");
/// Folder for the ways to QEMU. They are gone when the Cube ends.
const PLACE: &str = "/run/machine";
/// What the operating system reads at its first start.
const SEED: &str = "/etc/machine-seed";
/// QEMU needs memory in addition to that of the machine.
const OWN_MEMORY: u64 = 256;
/// The device of the kernel, and its numbers.
const DEVICE: &str = "/dev/kvm";
pub(crate) const NUMBERS: (u32, u32) = (10, 232);
/// Here, devices work. Elsewhere on the server, the kernel ignores them.
const DEVICES: &str = "/dev/qubefabric";

/// A virtual machine, as a manifest describes it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Machine {
    /// Number of its processors.
    pub processors: u32,
    /// Its memory in MiB. The Cube needs a little more.
    pub memory_mib: u64,
    /// Path of the volume with its disk. A temporary folder is possible as well.
    pub folder: String,
    /// Size of its disk in GiB. Only what it uses takes up room.
    pub disk_gib: u64,
    /// Where its disk is copied from at the first start. Otherwise it is empty.
    #[serde(default)]
    pub from: Option<String>,
    /// A disc that is inserted, for example for the installation.
    #[serde(default)]
    pub media: Option<String>,
    /// Ports of the machine that others reach at this Cube, like `80` or `53/udp`.
    #[serde(default)]
    pub ports: Vec<String>,
    /// Starts like a computer of today, with a security chip. Windows 11 needs that.
    #[serde(default)]
    pub uefi: bool,
    /// Has devices that every operating system knows. They are slower.
    #[serde(default)]
    pub common_devices: bool,
    /// What cloud-init in the machine does at the first start, for example creates a user.
    #[serde(default)]
    pub user_data: Option<String>,
}

impl Machine {
    /// Checks it against the rest of the manifest.
    pub(crate) fn check(&self, memory_mib: u64, folders: &[&str]) -> Result<(), String> {
        if cfg!(not(target_arch = "x86_64")) {
            return Err("virtual machines need a server with an x86-64 processor".to_owned());
        }
        if !(1..=256).contains(&self.processors) {
            return Err("a machine has between 1 and 256 processors".to_owned());
        }
        if self.memory_mib < 64 {
            return Err("a machine needs 64 MiB of memory or more".to_owned());
        }
        if memory_mib < self.memory_mib + OWN_MEMORY {
            return Err(format!(
                "memoryMib must be {OWN_MEMORY} more than that of the machine, or higher"
            ));
        }
        if !(1..=16 * 1024).contains(&self.disk_gib) {
            return Err("the disk of a machine has between 1 and 16384 GiB".to_owned());
        }
        if !folders.contains(&self.folder.as_str()) {
            return Err(format!(
                "{} must be a volume or a temporary folder of this Cube",
                self.folder
            ));
        }
        for address in self.from.iter().chain(&self.media) {
            let rest = address.strip_prefix("https://").unwrap_or_default();
            let is_plain = address.bytes().all(|byte| byte.is_ascii_graphic());
            if rest.is_empty() || !is_plain || address.len() > 2000 {
                return Err(format!("{address:?} must be an address with https://"));
            }
        }
        for (index, port) in self.ports.iter().enumerate() {
            parse_port(port).ok_or_else(|| format!("{port:?} must be a port"))?;
            if self.ports[..index].contains(port) {
                return Err(format!("the port {port} is listed twice"));
            }
        }
        Ok(())
    }

    /// The program of the Cube, with its arguments.
    pub(crate) fn command(&self) -> Vec<String> {
        let folder = self.folder.as_str();
        let firmware = if self.uefi { "uefi" } else { "" };
        let size = self.disk_gib.to_string();
        let from = self.from.as_deref().unwrap_or_default();
        let mut words: Vec<String> = ["/bin/sh", "-c", SCRIPT, "machine"]
            .iter()
            .chain(&[folder, &size, from, firmware])
            .map(|&word| word.to_owned())
            .collect();
        words.extend(self.options());
        words
    }

    fn options(&self) -> Vec<String> {
        let (disk, network) = if self.common_devices {
            ("ide-hd", "e1000e")
        } else {
            ("virtio-blk-pci", "virtio-net-pci")
        };
        let folder = escape(&self.folder);
        let secure = if self.uefi { ",smm=on" } else { "" };
        let mut options = vec![
            "-nodefaults".to_owned(),
            "-no-user-config".to_owned(),
            format!("-machine q35{secure}"),
            // The second one is slow, but works without help of the processor.
            "-accel kvm".to_owned(),
            "-accel tcg".to_owned(),
            "-cpu max".to_owned(),
            format!("-smp {}", self.processors),
            format!("-m {}", self.memory_mib),
            format!("-drive file={folder}/disk.qcow2,format=qcow2,if=none,id=disk,discard=unmap"),
            format!("-device {disk},drive=disk,bootindex=1"),
            format!("-netdev user,id=net{}", self.forwards()),
            format!("-device {network},netdev=net"),
            "-vga std".to_owned(),
            "-display none".to_owned(),
            "-device qemu-xhci".to_owned(),
            // The keyboard is the one that every computer of this kind has. Small systems
            // do not know any at USB. The pointer goes where the person points.
            "-device usb-tablet".to_owned(),
            "-device virtio-rng-pci".to_owned(),
            // What the machine writes to its first serial port is the output of the Cube.
            "-chardev stdio,id=serial,signal=off".to_owned(),
            "-serial chardev:serial".to_owned(),
            format!("-chardev socket,id=control,path={PLACE}/control,server=on,wait=off"),
            "-mon chardev=control,mode=control".to_owned(),
            format!("-chardev pipe,id=power,path={PLACE}/power"),
            "-mon chardev=power,mode=readline".to_owned(),
        ];
        if let Some(media) = &self.media {
            let media = escape(media);
            options.push(format!(
                "-drive file={media},format=raw,if=none,id=media,media=cdrom,readonly=on"
            ));
            options.push("-device ide-cd,drive=media,bus=ide.1,bootindex=2".to_owned());
        }
        if self.user_data.is_some() {
            options.push(format!(
                "-drive if=none,id=seed,format=raw,readonly=on,file.driver=vvfat,\
                 file.dir={SEED},file.label=cidata"
            ));
            options.push(format!("-device {disk},drive=seed"));
        }
        if self.uefi {
            let code = "/usr/share/OVMF/OVMF_CODE_4M.ms.fd";
            options.extend([
                "-global driver=cfi.pflash01,property=secure,value=on".to_owned(),
                format!("-drive if=pflash,format=raw,readonly=on,file={code}"),
                format!("-drive if=pflash,format=raw,file={folder}/firmware"),
                format!("-chardev socket,id=tpm,path={PLACE}/tpm"),
                "-tpmdev emulator,id=tpm,chardev=tpm".to_owned(),
                "-device tpm-crb,tpmdev=tpm".to_owned(),
            ]);
        }
        let parts = options.iter().flat_map(|option| option.splitn(2, ' '));
        parts.map(str::to_owned).collect()
    }

    fn forwards(&self) -> String {
        let ports = self.ports.iter().filter_map(|port| parse_port(port));
        ports
            .map(|(port, kind)| format!(",hostfwd={kind}::{port}-:{port}"))
            .collect()
    }

    /// Files for its first start.
    pub(crate) fn files(&self) -> Vec<Given> {
        let Some(data) = &self.user_data else {
            return Vec::new();
        };
        let given = |name: &str, content: String| Given {
            path: format!("{SEED}/{name}"),
            content,
            base64: false,
            executable: false,
        };
        // With other data, it does all of it once more.
        let sum = digest(data.as_bytes()).to_string();
        let name = sum.trim_start_matches("sha256:").get(..16);
        vec![
            given(
                "meta-data",
                // This is JSON and YAML at once.
                format!(
                    "{{\"instance-id\": \"machine-{}\"}}\n",
                    name.unwrap_or_default()
                ),
            ),
            given("user-data", data.clone()),
        ]
    }

    /// A folder for the ways to QEMU, and for pictures of its screen.
    pub(crate) fn place() -> Writable {
        Writable {
            path: PLACE.to_owned(),
            size_mib: 32,
        }
    }

    /// For people.
    pub(crate) fn describe(&self) -> String {
        let size = self.disk_gib;
        let mut text = format!(
            "{} processors, {} MiB memory, a disk of {size} GiB in {}",
            self.processors, self.memory_mib, self.folder
        );
        if !has_support() {
            text.push_str(
                ".\n          WARNING: this server cannot help it, so it will be VERY SLOW",
            );
        }
        let more = [
            self.from
                .as_ref()
                .map(|from| format!("its disk is copied from {from}, if it has none yet")),
            self.media
                .as_ref()
                .map(|media| format!("with the disc {media}")),
            self.uefi
                .then(|| "with UEFI and a security chip".to_owned()),
            (!self.ports.is_empty())
                .then(|| format!("others reach its ports {}", self.ports.join(", "))),
        ];
        for line in more.into_iter().flatten() {
            text = format!("{text},\n          {line}");
        }
        text
    }
}

/// Port and kind of a port like `53/udp`.
fn parse_port(text: &str) -> Option<(u16, &'static str)> {
    let (port, kind) = match text.strip_suffix("/udp") {
        Some(port) => (port, "udp"),
        None => (text, "tcp"),
    };
    let port = port.parse().ok().filter(|&port| port > 0)?;
    Some((port, kind))
}

/// For QEMU, a comma ends a value unless there are two of them.
fn escape(value: &str) -> String {
    value.replace(',', ",,")
}

/// Whether the processor of this server helps virtual machines.
#[must_use]
pub fn has_support() -> bool {
    Path::new(DEVICE).exists()
}

/// A device that only this user can open, if the server has it.
pub(crate) fn device(cube: &Id, user: u32) -> Result<Option<PathBuf>, Failure> {
    let what = "cannot prepare the device for virtual machines";
    if !has_support() {
        return Ok(None);
    }
    let created = DirBuilder::new()
        .recursive(true)
        .mode(0o755)
        .create(DEVICES);
    created.or_fail(ErrorCode::Unavailable, what)?;
    remove_device(cube)?;
    let path = Path::new(DEVICES).join(format!("{cube}-kvm"));
    let mode = Mode::RUSR | Mode::WUSR;
    let (major, minor) = NUMBERS;
    mknodat(
        CWD,
        &path,
        FileType::CharacterDevice,
        mode,
        makedev(major, minor),
    )
    .or_fail(ErrorCode::Unavailable, what)?;
    chown(&path, Some(user), Some(user)).or_fail(ErrorCode::Unavailable, what)?;
    Ok(Some(path))
}

/// Takes it away again.
pub(crate) fn remove_device(cube: &Id) -> Result<(), Failure> {
    match remove_file(Path::new(DEVICES).join(format!("{cube}-kvm"))) {
        Err(error) if error.kind() != ErrorKind::NotFound => {
            Err(error).or_fail(ErrorCode::Unavailable, "cannot remove a device")
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn machine() -> Machine {
        Machine {
            processors: 2,
            memory_mib: 1024,
            folder: "/machine".to_owned(),
            disk_gib: 10,
            from: Some("https://example.org/a,b.qcow2".to_owned()),
            media: None,
            ports: vec!["22".to_owned(), "53/udp".to_owned()],
            uefi: false,
            common_devices: false,
            user_data: None,
        }
    }

    #[test]
    #[cfg(target_arch = "x86_64")]
    fn a_machine_has_to_fit_into_its_cube() {
        let folders = ["/machine"];
        assert!(machine().check(1280, &folders).is_ok());
        assert!(machine().check(1024, &folders).is_err());
        assert!(machine().check(1280, &["/other"]).is_err());
        let wrong = |change: fn(&mut Machine)| {
            let mut machine = machine();
            change(&mut machine);
            machine.check(1280, &folders).is_err()
        };
        assert!(wrong(|machine| machine.processors = 0));
        assert!(wrong(|machine| machine.disk_gib = 0));
        assert!(wrong(|machine| machine.ports.push("22".to_owned())));
        assert!(wrong(|machine| machine.ports.push("0".to_owned())));
        assert!(wrong(
            |machine| machine.media = Some("/etc/passwd".to_owned())
        ));
        assert!(wrong(
            |machine| machine.from = Some("https://a b".to_owned())
        ));
    }

    #[test]
    fn every_option_is_a_word_of_its_own() {
        let words = machine().command();
        assert_eq!(
            words[4..8],
            ["/machine", "10", "https://example.org/a,b.qcow2", ""]
        );
        let after = |option: &str| {
            let place = words.iter().position(|word| word == option);
            words[place.unwrap() + 1].as_str()
        };
        assert_eq!(after("-m"), "1024");
        assert_eq!(
            after("-netdev"),
            "user,id=net,hostfwd=tcp::22-:22,hostfwd=udp::53-:53"
        );
        assert!(!words.iter().any(|word| word.contains("media=cdrom")));
        let mut other = machine();
        other.media = Some("https://example.org/a,b.iso".to_owned());
        let words = other.command();
        assert!(
            words
                .iter()
                .any(|word| word.contains("file=https://example.org/a,,b.iso,"))
        );
    }

    #[test]
    fn other_data_lets_the_machine_begin_anew() {
        let files = |data: &str| {
            let mut machine = machine();
            machine.user_data = Some(data.to_owned());
            machine.files()
        };
        assert!(machine().files().is_empty());
        assert_eq!(files("a")[1].content, "a");
        assert_ne!(files("a")[0], files("b")[0]);
    }
}
