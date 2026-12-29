//! `qf-keys`, the only service that talks to the key management service.
//!
//! It has no rights on this server and keeps nothing. Everything it needs comes
//! with each question, and only the helper with root rights may ask.

use std::io::Write;
use std::process::ExitCode;

use qf_service::{Service, answer, enter};
use qf_types::Failure;

fn main() -> ExitCode {
    match enter() {
        Ok(listener) => answer(
            &listener,
            Service::Keys,
            &[Service::Host],
            |_, question| -> Result<_, Failure> { qf_kms::answer(&question) },
        ),
        Err(failure) => {
            let _ = writeln!(std::io::stderr(), "qf-keys: {failure}");
            ExitCode::FAILURE
        }
    }
}
