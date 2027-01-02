//! `qf-api`, the service that administrators talk to.
//!
//! It listens on a local socket that everybody on the server may open. What
//! somebody may do depends on their signatures alone, never on their user
//! number.
//!
//! It has no rights of its own. It asks `qf-local` for the accounts, `qf-audit`
//! to record, and `qf-host` to carry out what a person has confirmed.

use std::io::Write;
use std::os::unix::net::UnixStream;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use qf_audit::Writer;
use qf_control::{Control, Executor, Outcome};
use qf_crypto::random_name;
use qf_protocol::{Greeting, Message, receive, send};
use qf_quorum::Registry;
use qf_service::{Errand, Report, Service, call, enter, serve};
use qf_types::{ErrorCode, Failure, OrFail};

/// The next question must arrive within this time.
const PATIENCE: Duration = Duration::from_secs(10);

fn main() -> ExitCode {
    let started = enter().and_then(|listener| {
        let control = Control::new(Box::new(Registry), Host, Writer)?;
        Ok((listener, Arc::new(control)))
    });
    match started {
        Ok((listener, control)) => serve(&listener, Service::Api, move |stream| {
            converse(&control, stream)
        }),
        Err(failure) => {
            let _ = writeln!(std::io::stderr(), "qf-api: {failure}");
            ExitCode::FAILURE
        }
    }
}

fn converse(control: &Control<Host, Writer>, stream: &UnixStream) -> Result<(), Failure> {
    let greeting = Greeting {
        nonce: random_name()?,
    };
    send(stream, &greeting)?;
    for number in 0.. {
        // Most leave after their only question.
        let message: Message = receive(stream, Some(PATIENCE))?;
        send(stream, &control.answer(&greeting.of(number), &message))?;
    }
    Ok(())
}

/// Lets `qf-host` do the work.
struct Host;

impl Executor for Host {
    fn run(&self, words: &[&str], input: &[u8]) -> Result<Outcome, Failure> {
        let input = String::from_utf8(input.to_vec()).or_fail(ErrorCode::Invalid, "order")?;
        let words = words.iter().map(|&word| word.to_owned()).collect();
        let Report { code, text } = call(Service::Host, &Errand { words, input })?;
        Ok(Outcome { code, text })
    }
}
