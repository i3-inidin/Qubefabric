//! `qf`, the command line of Qubefabric.
//!
//! This file only connects the process to [`command`]. It makes no decisions.

mod command;

use std::io::Write;
use std::process::ExitCode;

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect();
    let answer = command::answer(&arguments);

    // A closed pipe must not turn a failure into a success.
    let written = if answer.exit == command::Exit::Success {
        writeln!(std::io::stdout(), "{}", answer.text)
    } else {
        writeln!(std::io::stderr(), "{}", answer.text)
    };
    match written {
        Ok(()) => ExitCode::from(answer.exit as u8),
        Err(_) => ExitCode::FAILURE,
    }
}
