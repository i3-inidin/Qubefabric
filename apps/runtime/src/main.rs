//! `qf-runtime`, the part of Qubefabric that needs root rights.
//!
//! It is called by `qf` with checked, positional arguments and is not meant to
//! be used directly. **Development only:** permission checks and audit follow
//! in step 1.4. Until then it must not be installed on a server.

use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use qf_runtime::{Cube, Manifest, Stopped, start, status, stop, supervise};
use qf_types::{ErrorCode, Failure, Id, OrFail};

/// Exit codes shared with `qf`.
const FAILED: u8 = 1;
const NOT_AVAILABLE: u8 = 3;
const STILL_RUNNING: u8 = 4;

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect();
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    match run(&words) {
        Ok(code) => code,
        Err(failure) => {
            let _ = writeln!(std::io::stderr(), "{failure}");
            ExitCode::from(if failure.is_missing_function() {
                NOT_AVAILABLE
            } else {
                FAILED
            })
        }
    }
}

fn run(words: &[&str]) -> Result<ExitCode, Failure> {
    match words {
        ["start", name, manifest, images] => {
            let data = std::fs::read(manifest).or_fail(ErrorCode::Invalid, "Cube manifest")?;
            let instance = start(&cube(name)?, &Manifest::parse(&data)?, Path::new(images))?;
            say(&format!("cube {name} is running as {instance}"))
        }
        ["status", name] => say(&status(&cube(name)?)?.to_string()),
        ["stop", name] => stopped(name, false),
        ["stop", name, "force"] => stopped(name, true),
        ["supervise", name] => {
            supervise(&cube(name)?, std::io::stdout()).map(|()| ExitCode::SUCCESS)
        }
        _ => Err(Failure::new(ErrorCode::Invalid, "please use qf")),
    }
}

fn stopped(name: &str, force: bool) -> Result<ExitCode, Failure> {
    match stop(&cube(name)?, force)? {
        Stopped::Ended(end) => say(&format!("cube {name} has ended, {end}")),
        Stopped::StillRunning { seconds, noticed } => {
            let advice = if noticed {
                "It was asked to stop. Wait for it, or end it now and lose unsaved work:"
            } else {
                "Its program does not react to the stop signal. To end it, unsaved work is lost:"
            };
            let _ = writeln!(
                std::io::stderr(),
                "cube {name} is still running after {seconds} s and was not harmed.\n\
                 {advice}\n  qf cube stop {name} --force"
            );
            Ok(ExitCode::from(STILL_RUNNING))
        }
    }
}

fn cube(name: &str) -> Result<Cube, Failure> {
    Id::parse(name)
        .map(Cube::new)
        .or_fail(ErrorCode::Invalid, "invalid Cube name")
}

fn say(text: &str) -> Result<ExitCode, Failure> {
    writeln!(std::io::stdout(), "{text}").or_fail(ErrorCode::Unavailable, "cannot write")?;
    Ok(ExitCode::SUCCESS)
}
