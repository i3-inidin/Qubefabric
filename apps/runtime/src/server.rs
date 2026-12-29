//! Describes the server itself.

use qf_quorum::read;
use qf_runtime::{Cube, State, status};
use qf_types::Failure;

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
    for cube in Cube::all()? {
        let text = match status(&cube).map(|report| report.state) {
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
