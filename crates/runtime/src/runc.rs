//! Calls the container runtime, a separate program: `runc` for a Cube that shares
//! the kernel of the server, `runsc` for one with a kernel of its own (gVisor).
//! Both take the same orders.

use std::fs;
use std::io::PipeWriter;
use std::path::Path;
use std::process::{Child, Command, Stdio};

use qf_types::{ErrorCode, Failure, OrFail};

use crate::cube::Cube;
use crate::label::Label;
use crate::record::Record;

/// One of the two.
struct Tool {
    /// Fixed places. A search path could be changed to point to another program.
    places: [&'static str; 2],
    /// Its own state. It vanishes when the server restarts.
    root: &'static str,
    /// What it needs to know in addition.
    options: &'static [&'static str],
    /// What to do if it is missing.
    advice: &'static str,
}

const RUNC: Tool = Tool {
    places: ["/usr/sbin/runc", "/usr/bin/runc"],
    root: "/run/qubefabric-prototype/runc",
    options: &[],
    advice: "runc is not installed",
};
const RUNSC: Tool = Tool {
    places: ["/usr/bin/runsc", "/usr/local/bin/runsc"],
    root: "/run/qubefabric-prototype/runsc",
    // The network that the endpoint has prepared, not one of its own that would
    // lead past the endpoint.
    options: &["--network=host"],
    advice: "the label L2 needs gVisor, and runsc is not installed. How to install it is \
             written in docs/labels.md",
};

/// Whether the runtime for this label is installed.
pub(crate) fn check(label: Label) -> Result<(), Failure> {
    program(&tool(label)).map(|_| ())
}

/// Prepares the process. It waits inside its finished boundary and has not
/// run any code of the image yet. Its output goes to `output`.
pub(crate) fn create(cube: &Cube, instance: &str, output: PipeWriter) -> Result<i32, Failure> {
    let pid_file = cube.bundle().join("pid");
    let errors = output
        .try_clone()
        .or_fail(ErrorCode::Unavailable, "cannot connect output")?;
    let mut command = command(cube, &cube.runc_log())?;
    command.arg("create").arg("--bundle").arg(cube.bundle());
    command.arg("--pid-file").arg(&pid_file).arg(instance);
    command.stdout(output).stderr(errors);
    run(cube, command)?;
    fs::read_to_string(&pid_file)
        .or_fail(ErrorCode::UnknownOutcome, "the runtime named no process")?
        .trim()
        .parse()
        .or_fail(ErrorCode::UnknownOutcome, "the runtime named no process")
}

/// Lets the prepared process run the program of the image.
pub(crate) fn start(cube: &Cube, instance: &str) -> Result<(), Failure> {
    let mut command = command(cube, &cube.runc_log())?;
    command.arg("start").arg(instance);
    run(cube, command)
}

/// Runs a further program inside the boundary of a run, as `process` describes it.
/// Its number on the server is written to `number`, and its output goes to
/// `output`.
pub(crate) fn execute(
    cube: &Cube,
    instance: &str,
    process: &Path,
    number: &Path,
    output: PipeWriter,
) -> Result<Child, Failure> {
    let what = "cannot run a program in the Cube";
    let errors = output.try_clone().or_fail(ErrorCode::Unavailable, what)?;
    let mut command = command(cube, &cube.exec_log())?;
    command.arg("exec").arg("--process").arg(process);
    command.arg("--pid-file").arg(number).arg(instance);
    command.stdout(output).stderr(errors);
    command.spawn().or_fail(ErrorCode::Unavailable, what)
}

/// Ends whatever is left of a run and removes its resources. Succeeds if there
/// is nothing left.
pub(crate) fn delete(cube: &Cube, instance: &str) -> Result<(), Failure> {
    let mut command = command(cube, &cube.runc_log())?;
    command.arg("delete").arg("--force").arg(instance);
    run(cube, command)
}

const fn tool(label: Label) -> Tool {
    match label {
        Label::L1 => RUNC,
        Label::L2 => RUNSC,
    }
}

fn program(tool: &Tool) -> Result<&'static str, Failure> {
    let mut places = tool.places.into_iter();
    places
        .find(|place| Path::new(place).is_file())
        .ok_or_else(|| Failure::new(ErrorCode::Unavailable, tool.advice))
}

/// The runtime of the latest run, with everything that every order needs.
fn command(cube: &Cube, log: &Path) -> Result<Command, Failure> {
    let label = Record::load(cube)?.map_or_else(Label::default, |record| record.label);
    let tool = tool(label);
    let mut command = Command::new(program(&tool)?);
    command
        .env_clear()
        .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin");
    command.stdin(Stdio::null());
    command.stdout(Stdio::null()).stderr(Stdio::null());
    command.args(["--root", tool.root, "--log-format", "json", "--log"]);
    command.arg(log).args(tool.options);
    Ok(command)
}

fn run(cube: &Cube, mut command: Command) -> Result<(), Failure> {
    let _ = fs::remove_file(cube.runc_log());
    let status = command
        .status()
        .or_fail(ErrorCode::Unavailable, "cannot run the runtime")?;
    if status.success() {
        return Ok(());
    }
    let log = fs::read_to_string(cube.runc_log()).unwrap_or_default();
    let reason = last_error(&log).unwrap_or_else(|| format!("the runtime failed ({status})"));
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
