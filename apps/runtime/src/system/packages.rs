//! Newer packages of the system.

use std::fs;
use std::time::SystemTime;

use qf_types::Failure;
use serde::{Deserialize, Serialize};

use super::follow::{Progress, answer, program};

const APT: &str = "/usr/bin/apt-get";

/// A package with a newer version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Package {
    /// Its name.
    pub name: String,
    /// The version that is installed, if it is.
    pub from: Option<String>,
    /// The newer one.
    pub to: String,
    /// Whether it solves a security problem.
    pub security: bool,
}

/// Asks the package sources.
pub fn refresh() -> Result<(), Failure> {
    let mut update = apt();
    update.args(["-q", "update"]);
    answer(update).map(|_| ())
}

/// Everything that an update would install, without asking anybody again.
pub fn newer() -> Result<Vec<Package>, Failure> {
    let mut trial = apt();
    trial.args(["--just-print", "-q", "upgrade", "--with-new-pkgs"]);
    Ok(answer(trial)?.lines().filter_map(read).collect())
}

/// Installs all of it. Settings that somebody has changed stay as they are.
pub fn install(progress: &mut Progress) -> Result<(), Failure> {
    let mut upgrade = apt();
    upgrade.args(["-y", "-q", "upgrade", "--with-new-pkgs"]);
    progress.follow(upgrade, false, is_step)
}

/// Installs these, if they are missing.
pub fn add(names: &[String], progress: &mut Progress) -> Result<(), Failure> {
    let mut install = apt();
    install
        .args(["-y", "-q", "install", "--no-install-recommends"])
        .args(names);
    progress.follow(install, false, |_| false)
}

/// The same for an order that waits for it.
pub fn provide(names: &[String]) -> Result<(), Failure> {
    refresh()?;
    let mut install = apt();
    install
        .args(["-y", "-q", "install", "--no-install-recommends"])
        .args(names);
    answer(install).map(|_| ())
}

fn is_step(line: &str) -> bool {
    line.starts_with("Unpacking ") || line.starts_with("Setting up ")
}

/// `apt-get` that asks nobody and waits for others of its kind.
fn apt() -> std::process::Command {
    let mut command = program(APT);
    command
        .env("LC_ALL", "C")
        .env("DEBIAN_FRONTEND", "noninteractive")
        .env("NEEDRESTART_MODE", "a")
        .args(["-o", "DPkg::Lock::Timeout=600"])
        .args(["-o", "Dpkg::Options::=--force-confdef"])
        .args(["-o", "Dpkg::Options::=--force-confold"])
        .args(["-o", "Acquire::http::Timeout=60"]);
    command
}

/// One line such as `Inst curl [8.1-1] (8.1-2 Debian-Security:13/stable [amd64])`.
fn read(line: &str) -> Option<Package> {
    let (name, rest) = line.strip_prefix("Inst ")?.split_once(' ')?;
    let (from, rest) = match rest.strip_prefix('[') {
        Some(rest) => {
            let (from, rest) = rest.split_once(']')?;
            (Some(from.to_owned()), rest.trim_start())
        }
        None => (None, rest),
    };
    let (source, _) = rest.strip_prefix('(')?.split_once(')')?;
    Some(Package {
        name: name.to_owned(),
        from,
        to: source.split(' ').next()?.to_owned(),
        security: source.to_ascii_lowercase().contains("security"),
    })
}

/// Whether something that was installed only works after a restart.
pub fn needs_restart() -> bool {
    if fs::exists("/run/reboot-required").unwrap_or(false) {
        return true;
    }
    let running = fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default();
    newest_kernel().is_some_and(|newest| newest != running.trim())
}

fn newest_kernel() -> Option<String> {
    let kernels = fs::read_dir("/boot").ok()?.flatten().filter_map(|entry| {
        let name = entry.file_name().into_string().ok()?;
        let changed = entry.metadata().ok()?.modified().ok()?;
        Some((changed, name.strip_prefix("vmlinuz-")?.to_owned()))
    });
    let (_, newest): (SystemTime, String) = kernels.max()?;
    Some(newest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_apt_says_is_understood() {
        let line = "Inst libssl3t64 [3.5.1-1] (3.5.1-1+deb13u1 Debian-Security:13/stable-security \
                    [amd64]) []";
        let package = read(line).unwrap();
        assert_eq!(package.name, "libssl3t64");
        assert_eq!(package.from.as_deref(), Some("3.5.1-1"));
        assert_eq!(package.to, "3.5.1-1+deb13u1");
        assert!(package.security);
        let line = "Inst linux-image-6.12 (6.12.48-1 Debian:13.1/stable [amd64])";
        let package = read(line).unwrap();
        assert_eq!((package.from, package.security), (None, false));
        assert_eq!(read("Conf curl (8.1-2 Debian:13.1/stable [amd64])"), None);
    }
}
