//! Looks at the server and talks to its service manager.

use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

use qf_types::{ErrorCode, Failure, OrFail};

/// Programs from packages of the system, and their possible places.
const PACKAGES: [([&str; 2], &str); 7] = [
    (
        ["/usr/sbin/runc", "/usr/bin/runc"],
        "the package runc (apt install runc)",
    ),
    (
        ["/usr/sbin/ip", "/usr/bin/ip"],
        "the package iproute2 (apt install iproute2)",
    ),
    (
        ["/usr/sbin/nft", "/usr/bin/nft"],
        "the package nftables (apt install nftables)",
    ),
    (
        ["/usr/sbin/cryptsetup", "/sbin/cryptsetup"],
        "the package cryptsetup-bin (apt install cryptsetup-bin)",
    ),
    (
        ["/usr/sbin/mkfs.ext4", "/sbin/mkfs.ext4"],
        "the package e2fsprogs (apt install e2fsprogs)",
    ),
    (
        ["/usr/bin/curl", "/bin/curl"],
        "the package curl (apt install curl)",
    ),
    (
        [
            "/etc/ssl/certs/ca-certificates.crt",
            "/etc/ssl/ca-bundle.pem",
        ],
        "the package ca-certificates (apt install ca-certificates)",
    ),
];

/// Makes sure that this program runs as root.
pub fn as_root() -> Result<(), Failure> {
    if rustix::process::geteuid().is_root() {
        return Ok(());
    }
    Err(Failure::new(ErrorCode::Denied, "root rights are needed"))
}

/// Everything that Qubefabric needs but does not install itself.
pub fn missing() -> Vec<&'static str> {
    let mut missing = Vec::new();
    if !Path::new("/run/systemd/system").is_dir() {
        missing.push("systemd as service manager");
    }
    if !Path::new("/sys/fs/cgroup/cgroup.controllers").is_file() {
        missing.push("cgroup version 2");
    }
    for (places, package) in PACKAGES {
        if !places.iter().any(|place| Path::new(place).is_file()) {
            missing.push(package);
        }
    }
    missing
}

/// Name of the system, with a remark if it is not the tested one.
pub fn name() -> String {
    let text = fs::read_to_string("/etc/os-release").unwrap_or_default();
    let value = |key: &str| {
        let mut lines = text.lines();
        lines
            .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
            .map_or("unknown", |value| value.trim_matches('"'))
    };
    let tested = value("ID") == "debian" && value("VERSION_ID") == "13";
    let remark = if tested {
        ""
    } else {
        " (only Debian 13 is tested)"
    };
    format!("{}{remark}", value("PRETTY_NAME"))
}

/// Gives an order to the service manager.
pub fn systemctl(words: &[&str]) -> Result<(), Failure> {
    let what = "systemctl";
    let output = Command::new("/usr/bin/systemctl")
        .args(words)
        .env_clear()
        .stdin(Stdio::null())
        .output()
        .or_fail(ErrorCode::Unavailable, what)?;
    if output.status.success() {
        return Ok(());
    }
    let reason = String::from_utf8_lossy(&output.stderr);
    let text = format!("systemctl {}: {}", words.join(" "), reason.trim());
    Err(Failure::new(ErrorCode::Unavailable, text))
}
