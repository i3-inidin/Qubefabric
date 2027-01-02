//! Calls programs of the system.

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use qf_service::RUN;
use qf_types::{ErrorCode, Failure, OrFail};

/// Where programs of the system are. A search path could be changed.
const PLACES: [&str; 4] = ["/usr/sbin", "/usr/bin", "/sbin", "/bin"];
/// Programs that not every server has, and the packages that bring them.
const PACKAGES: [(&str, &str); 2] = [("vgcreate", "lvm2"), ("sfdisk", "fdisk")];

fn find(program: &str) -> Option<PathBuf> {
    let places = PLACES.iter().map(|place| Path::new(place).join(program));
    places.into_iter().find(|path| path.is_file())
}

/// Packages that have to be installed before any space can be taken.
#[must_use]
pub fn missing() -> Vec<String> {
    let missing = PACKAGES
        .iter()
        .filter(|(program, _)| find(program).is_none());
    missing.map(|(_, package)| (*package).to_owned()).collect()
}

/// Runs a program to its end and returns what it says.
pub(crate) fn run(program: &str, arguments: &[&str]) -> Result<String, Failure> {
    feed(program, arguments, "")
}

/// The same with some input.
pub(crate) fn feed(program: &str, arguments: &[&str], input: &str) -> Result<String, Failure> {
    let what = format!("cannot run {program}");
    let path = find(program).ok_or_else(|| {
        let text = format!("the program {program} is not installed");
        Failure::new(ErrorCode::Unavailable, text)
    })?;
    let mut child = Command::new(path)
        .args(arguments)
        .env_clear()
        .env("PATH", PLACES.join(":"))
        .env("LC_ALL", "C")
        .env("LVM_SUPPRESS_FD_WARNINGS", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .or_fail(ErrorCode::Unavailable, &what)?;
    if let Some(mut stdin) = child.stdin.take() {
        // If it ends early, its exit code tells why.
        let _ = stdin.write_all(input.as_bytes());
    }
    let output = child.wait_with_output();
    let output = output.or_fail(ErrorCode::UnknownOutcome, &what)?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    let reason = String::from_utf8_lossy(&output.stderr);
    let text = format!("{program}: {} ({})", reason.trim(), output.status);
    Err(Failure::new(ErrorCode::Unavailable, text))
}

/// Lets the system notice what has changed, such as a new device.
pub(crate) fn settle() {
    let _ = run("udevadm", &["settle", "--timeout", "15"]);
}

/// Only one change at a time.
pub(crate) fn lock() -> Result<File, Failure> {
    let what = "cannot lock the disks";
    let file = File::create(Path::new(RUN).join("storage.lock"));
    let file = file.or_fail(ErrorCode::Unavailable, what)?;
    file.lock().or_fail(ErrorCode::Unavailable, what)?;
    Ok(file)
}
