//! Describes the server itself.

use std::process::{Command, Stdio};

use qf_quorum::read;
use qf_runtime::{Cube, State, gateway_problem, has_gateway, outdated, status};
use qf_types::{ErrorCode, Failure, OrFail};

use crate::{address, alerts, backup, forward, guard, logs, root, sites, system, updates};

/// What an administrator should know about this server.
pub fn describe() -> Result<String, Failure> {
    let state = read()?;
    let protection = if state.protected {
        "a counter in the security chip notices a reset to an older state"
    } else {
        "NONE. After a restored backup, removed accounts and keys are valid again"
    };
    let mut lines = vec![
        "Release   prototype, not released for operation".to_owned(),
        format!("Reset     {protection}"),
        format!("State     revision {}", state.revision),
    ];
    lines.extend(system::describe());
    lines.extend(guard::describe());
    let gateway = if has_gateway() {
        "the gateway is there. What it lets through: qf internet list"
    } else {
        "the gateway is not running, nobody gets in or out"
    };
    lines.push(format!("Internet  {gateway}"));
    lines.extend(gateway_problem().map(|problem| format!("WARNING   {problem}")));
    lines.push(address::describe(&state));
    lines.extend(sites::warnings(&state));
    lines.push(root::about()?);
    lines.extend(logs::about());
    lines.extend(forward::describe());
    lines.extend(backup::warning()?.map(|text| format!("WARNING   {text}")));
    lines.extend(alerts::warning().map(|text| format!("WARNING   {text}")));
    lines.extend(updates::about()?);
    let outdated = outdated()?;
    if !outdated.is_empty() {
        lines.push(format!(
            "Earlier   {}\n\
             \u{20}         Around them, Qubefabric still runs in its former version. That ends with\n\
             \u{20}         their next start, or for the gateway as soon as nobody uses it",
            outdated.join(", ")
        ));
    }
    for cube in Cube::all()? {
        let report = status(&cube);
        let waits = matches!(&report, Ok(report) if report.waiting.is_some());
        let text = match report.map(|report| report.state) {
            Ok(State::Ended(_)) if waits => "waiting to be started again".to_owned(),
            Ok(State::Starting) => "starting".to_owned(),
            Ok(State::Running { .. }) => "running".to_owned(),
            Ok(State::Ending) => "ending".to_owned(),
            Ok(State::Ended(end)) => format!("ended, {end}"),
            Err(failure) => failure.to_string(),
        };
        lines.push(format!("Cube      {:<12} {text}", cube.name().as_str()));
    }
    Ok(lines.join("\n"))
}

/// Whether the whole server is shutting down or restarting.
pub fn is_shutting_down() -> Result<bool, Failure> {
    let mut command = Command::new("/usr/bin/systemctl");
    command.arg("is-system-running").env_clear();
    let output = command.stdin(Stdio::null()).output();
    let output = output.or_fail(ErrorCode::Unavailable, "cannot ask the system")?;
    Ok(output.stdout.trim_ascii() == b"stopping")
}
