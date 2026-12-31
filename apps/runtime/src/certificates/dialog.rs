//! Runs `qf-certificates` without any rights, and shows what it asks for.

use std::fs::{self, DirBuilder};
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{Ipv4Addr, TcpStream};
use std::os::unix::fs::{DirBuilderExt, chown};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use qf_crypto::bytes::text;
use qf_service::CERTIFICATES;
use qf_types::{ErrorCode, Failure, OrFail, printable};
use serde::Deserialize;
use serde_json::json;

use super::door::Door;
use super::{authority, place, show};
use crate::envoy::Shown;

const WHAT: &str = "cannot fetch the certificate";
/// Longest line it may say.
const LINE_LIMIT: u64 = 256 * 1024;
/// Longest reason that is shown.
const LONGEST: u64 = 1000;
/// So long it may take until a proof is shown.
const PATIENCE: Duration = Duration::from_secs(30);

/// What the program says.
#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Said {
    /// This text has to be found under this name.
    Wanted { token: String, answer: String },
    /// It has succeeded.
    Done { certificate: String },
}

/// Fetches a certificate for this name, in PEM form. The Cube `ingress` shows the
/// proof, or else this program.
pub fn ask(name: &str, request: &[u8], ingress: bool) -> Result<String, Failure> {
    let folder = place("certificate-work");
    clear(&folder)?;
    DirBuilder::new()
        .mode(0o700)
        .create(&folder)
        .and_then(|()| chown(&folder, Some(CERTIFICATES), Some(CERTIFICATES)))
        .or_fail(ErrorCode::Unavailable, WHAT)?;
    let mut child = run(&folder)?;
    let result = talk(&mut child, name, request, ingress);
    // Ends it if it goes on without a reason.
    let _ = child.kill();
    let mut reason = String::new();
    if let Some(stderr) = child.stderr.take() {
        let _ = stderr.take(LONGEST).read_to_string(&mut reason);
    }
    let _ = child.wait();
    clear(&folder)?;
    match (result, reason.trim()) {
        (Err(failure), "") => Err(failure),
        (Err(_), reason) => Err(Failure::new(ErrorCode::Unavailable, printable(reason))),
        (done, _) => done,
    }
}

fn run(folder: &Path) -> Result<Child, Failure> {
    let program = std::env::current_exe().or_fail(ErrorCode::Unavailable, WHAT)?;
    Command::new(program.with_file_name("qf-certificates"))
        .arg(folder)
        .env_clear()
        .current_dir("/")
        // Also takes away all further groups.
        .uid(CERTIFICATES)
        .gid(CERTIFICATES)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .or_fail(ErrorCode::Unavailable, "cannot start qf-certificates")
}

fn talk(
    child: &mut Child,
    name: &str,
    request: &[u8],
    ingress: bool,
) -> Result<String, Failure> {
    let failure = || Failure::new(ErrorCode::Unavailable, WHAT);
    let mut to = child.stdin.take().ok_or_else(failure)?;
    let mut from = BufReader::new(child.stdout.take().ok_or_else(failure)?);
    let authority = authority::current()?;
    let order = json!({
        "directory": authority.address,
        "trusted": authority.trusted,
        "account": authority::account()?,
        "name": name,
        "request": text(request),
    });
    writeln!(to, "{order}").or_fail(ErrorCode::Unavailable, WHAT)?;
    // Stays open until the certificate is there or something fails.
    let mut door: Option<Door> = None;
    loop {
        let mut line = String::new();
        let read = from.by_ref().take(LINE_LIMIT).read_line(&mut line);
        read.or_fail(ErrorCode::Unavailable, WHAT)?;
        match serde_json::from_str(&line).or_fail(ErrorCode::Unavailable, WHAT)? {
            Said::Done { certificate } => return Ok(certificate),
            Said::Wanted { token, answer } => {
                if !is_harmless(&token) || !answer.strip_prefix(&token).is_some_and(is_end) {
                    let text = "the authority wants something unusual to be shown";
                    return Err(Failure::new(ErrorCode::Denied, text));
                }
                let one = Shown {
                    name: name.to_owned(),
                    token,
                    answer,
                };
                if ingress {
                    show(Some(one.clone()))?;
                } else {
                    // The port has to be free for the next one.
                    drop(door.take());
                    door = Some(Door::open(&one.answer)?);
                }
                wait_until_shown(&one)?;
                writeln!(to, "published").or_fail(ErrorCode::Unavailable, WHAT)?;
            }
        }
    }
}

/// It becomes part of an address.
fn is_harmless(text: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    (16..=200).contains(&text.len()) && text.chars().all(plain)
}

fn is_end(text: &str) -> bool {
    text.strip_prefix('.').is_some_and(is_harmless)
}

/// Looks at this server itself first. If the authority found nothing, that would
/// count as a failed attempt there.
fn wait_until_shown(one: &Shown) -> Result<(), Failure> {
    let begun = Instant::now();
    while !is_shown(one).unwrap_or(false) {
        if begun.elapsed() > PATIENCE {
            let text = "the proof is not shown on port 80 of this server";
            return Err(Failure::new(ErrorCode::Unavailable, text));
        }
        sleep(Duration::from_millis(500));
    }
    Ok(())
}

fn is_shown(one: &Shown) -> std::io::Result<bool> {
    let limit = Some(Duration::from_secs(5));
    let mut line = TcpStream::connect((Ipv4Addr::LOCALHOST, 80))?;
    line.set_read_timeout(limit)?;
    line.set_write_timeout(limit)?;
    let Shown {
        name,
        token,
        answer,
    } = one;
    write!(
        line,
        "GET /.well-known/acme-challenge/{token} HTTP/1.1\r\n\
         Host: {name}\r\nConnection: close\r\n\r\n"
    )?;
    let mut found = String::new();
    line.take(LINE_LIMIT).read_to_string(&mut found)?;
    Ok(found.starts_with("HTTP/1.1 200") && found.ends_with(answer.as_str()))
}

fn clear(folder: &Path) -> Result<(), Failure> {
    match fs::remove_dir_all(folder) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        done => done.or_fail(ErrorCode::Unavailable, WHAT),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_authorities_usually_want_is_shown() {
        let token = "LoqXcYV8q5ONbJQxbmR7SCTNo3tiAXDfowyjxAjEuX0";
        assert!(is_harmless(token));
        assert!(is_end(".9jg46WB3rR_AHD-EBXdN7cBkH1WOu0tA3M9fm21mqTI"));
        for text in ["short", "../../../../../../etc", "a/b.c%d e f g h i j k"] {
            assert!(!is_harmless(text), "{text}");
        }
        assert!(!is_end("9jg46WB3rR_AHD-EBXdN7cBkH1WOu0tA3M9fm21mqTI"));
    }
}
