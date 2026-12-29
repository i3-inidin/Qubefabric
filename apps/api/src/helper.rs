//! Calls the helper with root rights.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use qf_control::{Executor, Outcome};
use qf_types::{ErrorCode, Failure, OrFail};

const WHAT: &str = "cannot run qf-runtime";

/// The program `qf-runtime` that lies next to this one.
pub struct Helper {
    program: PathBuf,
}

impl Helper {
    /// Finds the helper.
    pub fn find() -> Result<Self, Failure> {
        let program = std::env::current_exe()
            .or_fail(ErrorCode::Unavailable, WHAT)?
            .with_file_name("qf-runtime");
        if program.is_file() {
            return Ok(Self { program });
        }
        Err(Failure::new(
            ErrorCode::Unavailable,
            "qf-runtime is missing",
        ))
    }
}

impl Executor for Helper {
    fn run(&self, words: &[&str], input: &[u8]) -> Result<Outcome, Failure> {
        let mut child = Command::new(&self.program)
            .args(words)
            .env_clear()
            .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
            .current_dir("/")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .or_fail(ErrorCode::Unavailable, WHAT)?;
        if let Some(mut stdin) = child.stdin.take() {
            // A helper that refuses early does not read its input.
            let _ = stdin.write_all(input);
        }
        let output = child
            .wait_with_output()
            .or_fail(ErrorCode::UnknownOutcome, WHAT)?;
        let code = output
            .status
            .code()
            .and_then(|code| u8::try_from(code).ok());
        let Some(code) = code else {
            let text = "qf-runtime was interrupted, please check the state";
            return Err(Failure::new(ErrorCode::UnknownOutcome, text));
        };
        let text = if code == 0 {
            output.stdout
        } else {
            output.stderr
        };
        let text = String::from_utf8_lossy(&text).trim_end().to_owned();
        Ok(Outcome { code, text })
    }
}
