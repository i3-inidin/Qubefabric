//! `qf-certificates`, the program that fetches a certificate for a website.
//!
//! It speaks ACME (RFC 8555), as Let's Encrypt and many others do. Nothing that
//! comes from there is trusted here, so it has no rights: it is started with a
//! user number of its own and can only write to one folder. It never learns the
//! private key of the website, only a request that was made with it.
//!
//! The authority wants to see a certain text under the name of the website. This
//! program says which one, and waits until somebody else has published it.

mod authority;
mod signed;

use std::io::{BufRead, Read, Write, stderr, stdin, stdout};
use std::path::Path;
use std::process::ExitCode;

use authority::Authority;
use qf_types::{ErrorCode, Failure, OrFail};
use rustix::process::{
    DumpableBehavior, Signal, geteuid, set_dumpable_behavior, set_parent_process_death_signal,
};
use rustix::thread::set_no_new_privs;
use serde::Deserialize;
use serde_json::{Value, json};

/// Longest line that is read.
const LINE_LIMIT: u64 = 256 * 1024;

/// What to fetch. It comes from the helper with root rights, in one line.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Order {
    /// Address with the table of contents of the authority.
    directory: String,
    /// Its certificate, if the system does not know it.
    trusted: Option<String>,
    /// The key with which it recognizes this server.
    account: String,
    /// Name of the website.
    name: String,
    /// The request for the certificate in DER form.
    #[serde(with = "qf_crypto::bytes")]
    request: Vec<u8>,
}

fn main() -> ExitCode {
    let folder = std::env::args_os().nth(1).unwrap_or_default();
    let done = prepare()
        .and_then(|order| fetch(&order, Path::new(&folder)))
        .and_then(|certificate| tell(&json!({ "certificate": certificate })));
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            let _ = writeln!(stderr(), "{failure}");
            ExitCode::FAILURE
        }
    }
}

/// Gives up everything that could be misused and reads the order.
fn prepare() -> Result<Order, Failure> {
    let what = "cannot prepare the work";
    if geteuid().is_root() {
        let text = "this program does not work with root rights";
        return Err(Failure::new(ErrorCode::Denied, text));
    }
    set_parent_process_death_signal(Some(Signal::KILL)).or_fail(ErrorCode::Unavailable, what)?;
    set_no_new_privs(true).or_fail(ErrorCode::Unavailable, what)?;
    set_dumpable_behavior(DumpableBehavior::NotDumpable).or_fail(ErrorCode::Unavailable, what)?;
    serde_json::from_str(&line()?).or_fail(ErrorCode::Invalid, what)
}

fn fetch(order: &Order, folder: &Path) -> Result<String, Failure> {
    let mut authority = Authority::enter(order, folder)?;
    let place = authority.order(&order.name)?;
    for challenge in authority.challenges(&place)? {
        tell(&json!({ "token": challenge.token, "answer": challenge.answer }))?;
        if line()?.trim() != "published" {
            let text = "the proof for the authority was not published";
            return Err(Failure::new(ErrorCode::Unavailable, text));
        }
        authority.prove(&challenge)?;
    }
    authority.finish(&place, &order.request)
}

fn line() -> Result<String, Failure> {
    let mut line = String::new();
    let read = stdin().lock().take(LINE_LIMIT).read_line(&mut line);
    read.or_fail(ErrorCode::Unavailable, "nobody answers")?;
    Ok(line)
}

fn tell(message: &Value) -> Result<(), Failure> {
    let mut out = stdout().lock();
    let told = writeln!(out, "{message}").and_then(|()| out.flush());
    told.or_fail(ErrorCode::Unavailable, "nobody listens")
}
