//! `qf-audit`, the service that writes the audit.
//!
//! Its files belong to a user number of its own. Other services can add entries
//! and read them, but not change or delete any. Only the helper with root rights
//! can have it move them to another disk.

use std::io::Write;
use std::process::ExitCode;

use qf_audit::{Audit, answer as reply};
use qf_service::{Service, answer, enter};
use qf_types::{ErrorCode, Failure};

fn main() -> ExitCode {
    let started = enter().and_then(|listener| {
        let missing = || Failure::new(ErrorCode::Invalid, "no folder");
        let folder = Service::Audit.data().ok_or_else(missing)?;
        Ok((listener, Audit::open(&folder)?))
    });
    match started {
        Ok((listener, audit)) => {
            let callers = [Service::Api, Service::Host];
            answer(
                &listener,
                Service::Audit,
                &callers,
                move |caller, question| reply(&audit, caller, question),
            )
        }
        Err(failure) => {
            let _ = writeln!(std::io::stderr(), "qf-audit: {failure}");
            ExitCode::FAILURE
        }
    }
}
