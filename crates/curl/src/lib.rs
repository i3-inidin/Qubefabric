//! Asks a web server. The connection is made by `curl`, a separate program, with
//! the certificates of the system. It is always encrypted.

use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::Duration;

use qf_types::{ErrorCode, Failure, OrFail};

const WHAT: &str = "cannot run curl";
const PAUSE: Duration = Duration::from_millis(500);

/// How a request proves who is asking.
pub enum Proof<'a> {
    /// Not at all.
    None,
    /// With a name and a password.
    Account(&'a str, &'a str),
    /// With what the registry has issued for this.
    Token(&'a str),
}

/// Where to get what.
pub struct Request<'a> {
    /// Begins with `https://`.
    pub address: &'a str,
    /// Who is asking.
    pub proof: Proof<'a>,
    /// Types of documents that are understood.
    pub accept: &'a str,
    /// The answer is written here, and its first lines into `<file>.head`.
    pub to: &'a Path,
    /// Most bytes of the answer.
    pub limit: u64,
    /// Something to send: a file, and the type of its content.
    pub send: Option<(&'a Path, &'a str)>,
    /// Only trusts the authority in this file. Otherwise those of the system.
    pub authority: Option<&'a Path>,
}

/// Sends a request and returns the status of the answer. `watch` learns now and
/// then how much there is.
///
/// # Errors
///
/// Fails if there is no answer.
pub fn send(request: &Request<'_>, watch: impl Fn(u64)) -> Result<u16, Failure> {
    // Names and passwords do not belong into arguments: others can see those.
    let mut settings = String::new();
    match request.proof {
        Proof::None => {}
        Proof::Account(name, password) => {
            settings = format!("user = {}\n", quote(&format!("{name}:{password}")));
        }
        Proof::Token(token) => {
            let header = format!("Authorization: Bearer {token}");
            settings = format!("header = {}\n", quote(&header));
        }
    }
    let _ = fs::remove_file(request.to);
    let mut curl = Command::new("/usr/bin/curl");
    curl
        // First, or it reads settings of the user.
        .arg("--disable")
        .args(["--config", "-", "--silent", "--show-error", "--location"])
        .args(["--proto", "=https", "--proto-redir", "=https"])
        .args(["--connect-timeout", "20"])
        // Gives up if almost nothing arrives for a minute.
        .args(["--speed-limit", "1000", "--speed-time", "60"])
        .args(["--max-filesize", &request.limit.to_string()])
        .args(["--header", &format!("Accept: {}", request.accept)])
        .args(["--write-out", "%{http_code}", "--output"])
        .arg(request.to)
        .arg("--dump-header")
        .arg(head(request.to))
        .args(["--url", request.address]);
    match request.send {
        // What was sent once may not be sent again.
        Some((file, kind)) => {
            curl.args(["--header", &format!("Content-Type: {kind}")]);
            let mut content = OsString::from("@");
            content.push(file);
            curl.arg("--data-binary").arg(content);
        }
        // Some servers want to be asked again in an hour. A person decides that.
        None => {
            curl.args(["--retry", "3", "--retry-max-time", "60"]);
        }
    }
    if let Some(authority) = request.authority {
        curl.arg("--cacert").arg(authority);
    }
    let mut child = curl
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .or_fail(ErrorCode::Unavailable, WHAT)?;
    if let Some(mut stdin) = child.stdin.take() {
        // If curl ends early, its exit code tells why.
        let _ = stdin.write_all(settings.as_bytes());
    }
    while child
        .try_wait()
        .or_fail(ErrorCode::Unavailable, WHAT)?
        .is_none()
    {
        watch(fs::metadata(request.to).map_or(0, |data| data.len()));
        sleep(PAUSE);
    }
    let output = child
        .wait_with_output()
        .or_fail(ErrorCode::Unavailable, WHAT)?;
    if !output.status.success() {
        let reason = String::from_utf8_lossy(&output.stderr);
        let reason = reason.trim().trim_start_matches("curl: ").to_owned();
        return Err(Failure::new(ErrorCode::Unavailable, reason));
    }
    let status = String::from_utf8_lossy(&output.stdout);
    let status = status.trim().parse();
    status.or_fail(ErrorCode::Unavailable, "status of the answer")
}

/// The value of a header in the last answer.
#[must_use]
pub fn header(to: &Path, name: &str) -> Option<String> {
    let head = fs::read_to_string(head(to)).ok()?;
    let mut values = head.lines().filter_map(|line| {
        let (found, value) = line.split_once(':')?;
        found
            .eq_ignore_ascii_case(name)
            .then(|| value.trim().to_owned())
    });
    values.next_back()
}

fn head(to: &Path) -> std::path::PathBuf {
    to.with_extension("head")
}

/// A value for the settings of curl.
fn quote(text: &str) -> String {
    let mut quoted = String::from("\"");
    for character in text.chars() {
        match character {
            '"' | '\\' => quoted.extend(['\\', character]),
            // Would end the line.
            character if character.is_control() => {}
            character => quoted.push(character),
        }
    }
    quoted.push('"');
    quoted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_password_cannot_add_settings() {
        assert_eq!(quote("a\"b\\c"), r#""a\"b\\c""#);
        assert_eq!(quote("a\nurl = b"), "\"aurl = b\"");
    }
}
