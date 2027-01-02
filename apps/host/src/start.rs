//! Starts the other services and starts them again if they end.

use std::fs::File;
use std::io::{self, Write};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixListener;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::time::Duration;

use qf_service::Service;
use qf_types::{ErrorCode, Failure, OrFail};

/// The security chip as offered by the kernel to several programs.
const CHIP: &str = "/dev/tpmrm0";
/// Pause before a service is started again.
const PAUSE: Duration = Duration::from_secs(1);

/// Finds a program that lies next to this one.
pub fn sibling(name: &str) -> Result<PathBuf, Failure> {
    let what = "cannot find the other programs";
    let path = std::env::current_exe().or_fail(ErrorCode::Unavailable, what)?;
    let path = path.with_file_name(name);
    if path.is_file() {
        return Ok(path);
    }
    let text = format!("the program {} is missing", path.display());
    Err(Failure::new(ErrorCode::Unavailable, text))
}

/// Keeps a service running for as long as this one runs. `chip` says whether the
/// security chip may be used.
pub fn keep_running(service: Service, listener: UnixListener, chip: bool) -> Result<(), Failure> {
    let program = sibling(service.name())?;
    let socket = OwnedFd::from(listener);
    // The thread lives as long as the service: the kernel ends a service when
    // the thread that started it is gone.
    std::thread::spawn(move || {
        loop {
            let result = run(service, &program, &socket, chip);
            let text = result.unwrap_or_else(|error| error.to_string());
            let _ = writeln!(io::stderr(), "qf-host: {} ended, {text}", service.name());
            std::thread::sleep(PAUSE);
        }
    });
    Ok(())
}

/// Opens the partitions of this server before anybody needs them.
pub fn open_partitions() -> Result<(), Failure> {
    let result = Command::new(sibling("qf-runtime")?)
        .arg("storage-open")
        .env_clear()
        .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
        .current_dir("/")
        .stdin(Stdio::null())
        .status();
    if !result.as_ref().is_ok_and(ExitStatus::success) {
        let _ = writeln!(io::stderr(), "qf-host: partitions did not open, {result:?}");
    }
    Ok(())
}

/// Keeps a helper with this duty running.
pub fn keep_helping(duty: &'static str) -> Result<(), Failure> {
    let program = sibling("qf-runtime")?;
    std::thread::spawn(move || {
        loop {
            let mut command = Command::new(&program);
            command
                .arg(duty)
                .env_clear()
                .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin");
            command.current_dir("/").stdin(Stdio::null());
            let ended = command.stdout(Stdio::null()).status();
            let _ = writeln!(io::stderr(), "qf-host: qf-runtime {duty} ended, {ended:?}");
            std::thread::sleep(PAUSE);
        }
    });
    Ok(())
}

fn run(service: Service, program: &Path, socket: &OwnedFd, chip: bool) -> io::Result<String> {
    let mut command = Command::new(program);
    command
        .env_clear()
        .current_dir("/")
        // Also takes away all further groups.
        .uid(service.user())
        .gid(service.user())
        .stdin(socket.try_clone()?)
        .stdout(Stdio::null());
    if chip
        && service == Service::Local
        && let Ok(chip) = File::options().read(true).write(true).open(CHIP)
    {
        command.arg("chip").stdout(chip);
    }
    Ok(command.spawn()?.wait()?.to_string())
}
