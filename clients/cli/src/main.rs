//! `qf`, the command line of Qubefabric.
//!
//! This file only connects the process to [`command`]. It makes no decisions.

mod command;

use std::io::Write;
use std::process::{Command, ExitCode};

use command::Action;

const USAGE: u8 = 2;

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect();
    match command::decide(&arguments) {
        // A closed pipe must not turn a failure into a success.
        Action::Show(text) => match writeln!(std::io::stdout(), "{text}") {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::FAILURE,
        },
        Action::Refuse(text) => {
            let _ = writeln!(std::io::stderr(), "{text}");
            ExitCode::from(USAGE)
        }
        Action::Order(program, arguments) => call(program, &arguments),
    }
}

/// Calls the helper that lies next to this program and passes on its result.
fn call(program: &str, arguments: &[String]) -> ExitCode {
    let status = std::env::current_exe()
        .map(|path| path.with_file_name(program))
        .and_then(|path| Command::new(path).args(arguments).status());
    match status {
        // Without an exit code the helper was ended from outside.
        Ok(status) => status
            .code()
            .and_then(|code| u8::try_from(code).ok())
            .map_or(ExitCode::FAILURE, ExitCode::from),
        Err(error) => {
            let _ = writeln!(std::io::stderr(), "cannot run {program}: {error}");
            ExitCode::FAILURE
        }
    }
}
