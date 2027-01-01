//! Calls programs of the system.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use qf_types::{ErrorCode, Failure, OrFail};

/// A program with its fixed places. A search path could be changed to point to
/// another one.
#[derive(Clone, Copy)]
pub(crate) enum Tool {
    Cryptsetup,
    Filesystem,
    Mount,
    Unmount,
    Freeze,
    Resize,
}

impl Tool {
    const fn places(self) -> [&'static str; 2] {
        match self {
            Self::Cryptsetup => ["/usr/sbin/cryptsetup", "/sbin/cryptsetup"],
            Self::Filesystem => ["/usr/sbin/mkfs.ext4", "/sbin/mkfs.ext4"],
            Self::Mount => ["/usr/bin/mount", "/bin/mount"],
            Self::Unmount => ["/usr/bin/umount", "/bin/umount"],
            Self::Freeze => ["/usr/sbin/fsfreeze", "/sbin/fsfreeze"],
            Self::Resize => ["/usr/sbin/resize2fs", "/sbin/resize2fs"],
        }
    }

    pub(crate) fn command(self) -> Result<Command, Failure> {
        let places = self.places();
        let found = places.into_iter().find(|place| Path::new(place).is_file());
        let program = found.ok_or_else(|| {
            let text = format!("the program {} is not installed", places[0]);
            Failure::new(ErrorCode::Unavailable, text)
        })?;
        let mut command = Command::new(program);
        command
            .env_clear()
            .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
            .env("LC_ALL", "C");
        Ok(command)
    }
}

/// Runs a program to its end. A secret goes to its input and never into its
/// arguments, which everybody on the server can see.
pub(crate) fn run(command: &mut Command, input: &[u8]) -> Result<(), Failure> {
    let name = command.get_program().to_string_lossy().into_owned();
    let what = format!("cannot run {name}");
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .or_fail(ErrorCode::Unavailable, &what)?;
    if let Some(mut stdin) = child.stdin.take() {
        // If it ends early, its exit code tells why.
        let _ = stdin.write_all(input);
    }
    let output = child.wait_with_output();
    let output = output.or_fail(ErrorCode::UnknownOutcome, &what)?;
    if output.status.success() {
        return Ok(());
    }
    let reason = String::from_utf8_lossy(&output.stderr);
    let text = format!("{name}: {} ({})", reason.trim(), output.status);
    Err(Failure::new(ErrorCode::Unavailable, text))
}
