//! `qf-issuer`, the service that gives every run of a Cube its identity.
//!
//! Its key belongs to a user number of its own and never leaves this program.
//! Only the supervisor of a Cube, which runs as root, is served.

use std::io::Write;
use std::process::ExitCode;

use qf_identity::{Issued, Issuer, Request};
use qf_service::{Service, answer, enter};
use qf_types::{ErrorCode, Failure};

fn main() -> ExitCode {
    let started = enter().and_then(|listener| {
        let missing = || Failure::new(ErrorCode::Invalid, "no folder");
        let folder = Service::Issuer.data().ok_or_else(missing)?;
        Ok((listener, Issuer::open(&folder)?))
    });
    match started {
        Ok((listener, issuer)) => answer(
            &listener,
            Service::Issuer,
            &[Service::Host],
            move |_, asked| {
                let damaged = || Failure::new(ErrorCode::Invalid, "damaged request");
                let request = Request::from_document(asked).ok_or_else(damaged)?;
                Issued::new(&issuer.issue(request)?, issuer.public())
            },
        ),
        Err(failure) => {
            let _ = writeln!(std::io::stderr(), "qf-issuer: {failure}");
            ExitCode::FAILURE
        }
    }
}
