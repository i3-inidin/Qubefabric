//! Calls the container runtime `runc`, a separate program.

use std::fs;
use std::io::PipeWriter;
use std::path::Path;
use std::process::{Command, Stdio};

use qf_types::{ErrorCode, Failure, OrFail};

use crate::cube::Cube;

/// Fixed places. A search path could be changed to point to another program.
const PLACES: [&str; 2] = ["/usr/sbin/runc", "/usr/bin/runc"];
/// The runtime's own state. It vanishes when the server restarts.
const ROOT: &str = "/run/qubefabric-prototype/runc";

/// Whether the runtime is installed.
pub(crate) fn check() -> Result<(), Failure> {
    program().map(|_| ())
}

/// Prepares the process. It waits inside its finished boundary and has not
/// run any code of the image yet. Its output goes to `output`.
pub(crate) fn create(cube: &Cube, instance: &str, output: PipeWriter) -> Result<i32, Failure> {
    let pid_file = cube.bundle().join("pid");
    let errors = output
        .try_clone()
        .or_fail(ErrorCode::Unavailable, "cannot connect output")?;
    let mut command = command(cube)?;
    command.arg("create").arg("--bundle").arg(cube.bundle());
    command.arg("--pid-file").arg(&pid_file).arg(instance);
    command.stdout(output).stderr(errors);
    run(cube, command)?;
    fs::read_to_string(&pid_file)
        .or_fail(ErrorCode::UnknownOutcome, "runc named no process")?
        .trim()
        .parse()
        .or_fail(ErrorCode::UnknownOutcome, "runc named no process")
}

/// Lets the prepared process run the program of the image.
pub(crate) fn start(cube: &Cube, instance: &str) -> Result<(), Failure> {
    let mut command = command(cube)?;
    command.arg("start").arg(instance);
    run(cube, command)
}

/// Ends whatever is left of a run and removes its resources. Succeeds if there
/// is nothing left.
pub(crate) fn delete(cube: &Cube, instance: &str) -> Result<(), Failure> {
    let mut command = command(cube)?;
    command.arg("delete").arg("--force").arg(instance);
    run(cube, command)
}

fn program() -> Result<&'static str, Failure> {
    PLACES
        .into_iter()
        .find(|place| Path::new(place).is_file())
        .ok_or_else(|| Failure::new(ErrorCode::Unavailable, "runc is not installed"))
}

fn command(cube: &Cube) -> Result<Command, Failure> {
    let mut command = Command::new(program()?);
    command
        .env_clear()
        .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin");
    command.stdin(Stdio::null());
    command.stdout(Stdio::null()).stderr(Stdio::null());
    command.args(["--root", ROOT, "--log-format", "json", "--log"]);
    command.arg(cube.runc_log());
    Ok(command)
}

fn run(cube: &Cube, mut command: Command) -> Result<(), Failure> {
    let _ = fs::remove_file(cube.runc_log());
    let status = command
        .status()
        .or_fail(ErrorCode::Unavailable, "cannot run runc")?;
    if status.success() {
        return Ok(());
    }
    let log = fs::read_to_string(cube.runc_log()).unwrap_or_default();
    let reason = last_error(&log).unwrap_or_else(|| format!("runc failed ({status})"));
    Err(Failure::new(ErrorCode::Invalid, reason))
}

fn last_error(log: &str) -> Option<String> {
    log.lines()
        .rev()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .find(|entry| entry["level"] == "error")
        .and_then(|entry| entry["msg"].as_str().map(str::to_owned))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_latest_error_is_reported() {
        let log = "{\"level\":\"error\",\"msg\":\"first\"}\nnoise\n\
                   {\"level\":\"error\",\"msg\":\"second\"}\n{\"level\":\"info\",\"msg\":\"x\"}\n";
        assert_eq!(last_error(log).as_deref(), Some("second"));
        assert_eq!(last_error(""), None);
    }
}
