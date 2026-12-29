//! `qf-local`, the local authority of a single server.
//!
//! It confirms who may sign in, whose signatures count for images, and which
//! Cubes may reach each other. Reading
//! is open to `qf-api`, changing only to root. `qf-issuer` only gets the signed
//! confirmation of which state is in force.

use std::fs::File;
use std::io::{Write, stdout};
use std::os::fd::AsFd;
use std::process::ExitCode;
use std::sync::{Mutex, PoisonError};

use qf_chip::Chip;
use qf_quorum::{Authority, Counter, Question, Reply, TpmCounter};
use qf_service::{Service, answer, enter};
use qf_types::{ErrorCode, Failure, OrFail};

fn main() -> ExitCode {
    let started = enter().and_then(|listener| {
        let missing = || Failure::new(ErrorCode::Invalid, "no folder");
        let folder = Service::Local.data().ok_or_else(missing)?;
        Ok((listener, Authority::new(&folder, counter()?)))
    });
    match started {
        Ok((listener, authority)) => {
            let callers = [Service::Api, Service::Host, Service::Issuer];
            let authority = Mutex::new(authority);
            answer(&listener, Service::Local, &callers, move |caller, asked| {
                let mut authority = authority.lock().unwrap_or_else(PoisonError::into_inner);
                match asked {
                    Question::Standing => authority.standing().map(Reply::Standing),
                    Question::Read if caller != Service::Issuer => {
                        authority.state().cloned().map(Reply::State)
                    }
                    Question::Change(change) if caller == Service::Host => {
                        authority.change(change).cloned().map(Reply::State)
                    }
                    Question::Sheet { service, identity } if caller == Service::Host => {
                        authority.sheet(&service, &identity).map(Reply::Sheet)
                    }
                    Question::Read | Question::Change(_) | Question::Sheet { .. } => {
                        let text = "only root may ask for that";
                        Err(Failure::new(ErrorCode::Denied, text))
                    }
                }
            })
        }
        Err(failure) => {
            let _ = writeln!(std::io::stderr(), "qf-local: {failure}");
            ExitCode::FAILURE
        }
    }
}

/// The counter in the security chip. `qf-host` opened the chip and handed it
/// over as standard output, because this service has no right to do that. It
/// says so with the word `chip`.
fn counter() -> Result<Option<Box<dyn Counter>>, Failure> {
    if std::env::args().nth(1).as_deref() != Some("chip") {
        return Ok(None);
    }
    let chip = stdout().as_fd().try_clone_to_owned();
    let chip = File::from(chip.or_fail(ErrorCode::Unavailable, "security chip")?);
    match TpmCounter::open(Chip(chip)) {
        Ok(counter) => Ok(counter.map(|counter| Box::new(counter) as Box<dyn Counter>)),
        // Something foreign is in its place, so the counter does not exist. If
        // the state needs one, everybody who asks gets to know that.
        Err(failure) if failure.code() == ErrorCode::Conflict => Ok(None),
        Err(failure) => Err(failure),
    }
}
