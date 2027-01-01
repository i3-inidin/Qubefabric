//! Stricter settings of SSH and of the kernel.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use qf_types::{ErrorCode, Failure, OrFail};

use super::file;
use crate::care::{load, save};
use crate::system::{answer, program};

const SSHD: &str = "/usr/sbin/sshd";
/// The first file that names a setting counts, so this one comes early.
const SSH_FILE: &str = "/etc/ssh/sshd_config.d/10-qubefabric.conf";
const SSH_TEXT: &str = "\
# Written by Qubefabric. To undo it, use its web interface or: qf server harden
PasswordAuthentication no
KbdInteractiveAuthentication no
PermitRootLogin prohibit-password
";
const KERNEL_FILE: &str = "/etc/sysctl.d/90-qubefabric.conf";
/// None of them stands in the way of Cubes.
const KERNEL: [(&str, &str); 12] = [
    // Addresses in the kernel and its messages help attackers.
    ("kernel.kptr_restrict", "2"),
    ("kernel.dmesg_restrict", "1"),
    // Programs in the kernel are only for root.
    ("kernel.unprivileged_bpf_disabled", "2"),
    ("net.core.bpf_jit_harden", "2"),
    // Only parents look into a process.
    ("kernel.yama.ptrace_scope", "1"),
    // Traps with files in folders that everybody can write to.
    ("fs.protected_fifos", "2"),
    ("fs.protected_regular", "2"),
    // Nobody on the network tells this server other ways.
    ("net.ipv4.conf.all.accept_redirects", "0"),
    ("net.ipv4.conf.all.send_redirects", "0"),
    ("net.ipv4.conf.all.accept_source_route", "0"),
    ("net.ipv6.conf.all.accept_redirects", "0"),
    ("net.ipv4.tcp_syncookies", "1"),
];

/// What SSH says about itself, in lowercase.
fn ssh() -> Option<String> {
    let mut sshd = program(SSHD);
    sshd.arg("-T");
    answer(sshd).ok()
}

/// The ports of SSH, none if there is no SSH.
pub(super) fn ssh_ports() -> Vec<u16> {
    let text = ssh().unwrap_or_default();
    let ports = text.lines().filter_map(|line| line.strip_prefix("port "));
    ports.filter_map(|port| port.trim().parse().ok()).collect()
}

/// Whether passwords are accepted. Nothing if there is no SSH.
pub(super) fn takes_passwords() -> Option<bool> {
    let text = ssh()?;
    let is = |name: &str| text.lines().any(|line| line == format!("{name} yes"));
    Some(is("passwordauthentication") || is("kbdinteractiveauthentication"))
}

/// Whether somebody could still sign in with a key.
pub(super) fn has_key() -> bool {
    let users = fs::read_to_string("/etc/passwd").unwrap_or_default();
    let mut homes = users.lines().filter_map(|line| {
        let mut parts = line.split(':').skip(5);
        let (home, shell) = (parts.next()?, parts.next()?);
        (!shell.ends_with("nologin") && !shell.ends_with("false")).then(|| PathBuf::from(home))
    });
    homes.any(|home| {
        let keys = fs::read_to_string(home.join(".ssh/authorized_keys"));
        keys.is_ok_and(|keys| {
            let mut lines = keys.lines().map(str::trim);
            lines.any(|line| !line.is_empty() && !line.starts_with('#'))
        })
    })
}

/// Decides about passwords. If SSH does not follow, everything stays as it was.
pub(super) fn refuse_passwords(refused: bool) -> Result<(), Failure> {
    if !refused {
        remove(SSH_FILE)?;
        return reload();
    }
    if !has_key() {
        let text = "nobody has a key for SSH on this server yet, so nobody could sign in any \
                    more. Add one first: ssh-copy-id";
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    write(SSH_FILE, SSH_TEXT)?;
    let done = match takes_passwords() {
        Some(false) => reload(),
        Some(true) => {
            let text = "another file with settings of SSH decides about that. Look for \
                        PasswordAuthentication in /etc/ssh";
            Err(Failure::new(ErrorCode::Conflict, text))
        }
        None => {
            let text = "there is no SSH on this server, or its settings are wrong";
            Err(Failure::new(ErrorCode::Unavailable, text))
        }
    };
    if done.is_err() {
        remove(SSH_FILE)?;
    }
    done
}

/// Who is signed in stays so.
fn reload() -> Result<(), Failure> {
    let mut systemctl = program("/usr/bin/systemctl");
    // Each connection of a socket unit reads the settings anew.
    systemctl.args(["try-reload-or-restart", "ssh.service"]);
    answer(systemctl).map(|_| ())
}

/// Whether the stricter settings of the kernel are in use.
pub(super) fn is_kernel_strict() -> bool {
    Path::new(KERNEL_FILE).exists()
}

/// Uses them, or returns to those before.
pub(super) fn set_kernel(strict: bool) -> Result<(), Failure> {
    if !strict {
        remove(KERNEL_FILE)?;
        let before: BTreeMap<String, String> = load(&file("kernel.json"))?.unwrap_or_default();
        for (name, value) in before {
            // Some of them cannot be loosened before the next restart.
            let _ = fs::write(path(&name), value);
        }
        return Ok(());
    }
    if !is_kernel_strict() {
        let before = KERNEL.iter().filter_map(|(name, _)| {
            let value = fs::read_to_string(path(name)).ok()?;
            Some(((*name).to_owned(), value.trim().to_owned()))
        });
        save(
            &file("kernel.json"),
            &before.collect::<BTreeMap<String, String>>(),
        )?;
    }
    let mut text = "# Written by Qubefabric. To undo it, use its web interface or: qf server \
                    harden\n"
        .to_owned();
    for (name, value) in KERNEL {
        let present = fs::read_to_string(path(name)).unwrap_or_default();
        // A missing one belongs to something this kernel does not have. What is
        // stricter already stays.
        let Ok(present) = present.trim().parse::<u32>() else {
            continue;
        };
        let is_stricter = name == "kernel.yama.ptrace_scope" && present > 1
            || name == "kernel.unprivileged_bpf_disabled" && present > 0;
        if !is_stricter {
            fs::write(path(name), value).or_fail(ErrorCode::Unavailable, name)?;
            text.push_str(&format!("{name} = {value}\n"));
        }
    }
    write(KERNEL_FILE, &text)
}

fn path(name: &str) -> PathBuf {
    Path::new("/proc/sys").join(name.replace('.', "/"))
}

fn write(path: &str, text: &str) -> Result<(), Failure> {
    let folder = Path::new(path).parent().unwrap_or(Path::new("/"));
    fs::create_dir_all(folder)
        .and_then(|()| fs::write(path, text))
        .or_fail(ErrorCode::Unavailable, path)
}

fn remove(path: &str) -> Result<(), Failure> {
    match fs::remove_file(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        done => done.or_fail(ErrorCode::Unavailable, path),
    }
}
