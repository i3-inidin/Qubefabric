//! Hands messages over. The program that does it has no rights.

use std::fs::{self, DirBuilder};
use std::io::ErrorKind;
use std::os::unix::fs::{DirBuilderExt, chown};
use std::path::{Path, PathBuf};

use qf_curl::{Mail, Proof, Request, USUAL_PATIENCE, mail};
use qf_service::{ALERTS, RUN};
use qf_types::{ErrorCode, Failure, OrFail, date, now};
use serde_json::json;

use super::target::Target;
use crate::usage;

const WHAT: &str = "cannot send the message";
/// Nobody reads the answer.
const LIMIT: u64 = 1024 * 1024;

/// Sends one message.
pub(super) fn send(target: &Target, text: &str) -> Result<(), Failure> {
    let done = Folder::create().and_then(|folder| folder.hand_over(target, text));
    done.map_err(|failure| {
        let text = format!("{} did not accept it: {failure}", target.about());
        Failure::new(failure.code(), text)
    })
}

/// Holds a message until it is sent. Only the user for messages can read it.
pub struct Folder(PathBuf);

impl Folder {
    pub fn create() -> Result<Self, Failure> {
        // A test and a real message may be sent at the same time.
        let path = Path::new(RUN).join(format!("alert-{}", qf_crypto::random_name()?));
        let created = DirBuilder::new().mode(0o700).create(&path);
        created.or_fail(ErrorCode::Unavailable, WHAT)?;
        let folder = Self(path);
        let given = chown(&folder.0, Some(ALERTS), Some(ALERTS));
        given.or_fail(ErrorCode::Unavailable, WHAT)?;
        Ok(folder)
    }

    /// Where a file of this name lies.
    pub fn place(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    pub fn file(&self, name: &str, content: &str) -> Result<PathBuf, Failure> {
        let path = self.0.join(name);
        fs::write(&path, content)
            .and_then(|()| chown(&path, Some(ALERTS), Some(ALERTS)))
            .or_fail(ErrorCode::Unavailable, WHAT)?;
        Ok(path)
    }

    fn hand_over(&self, target: &Target, text: &str) -> Result<(), Failure> {
        let host = usage::host();
        let authority = if target.certificate.is_empty() {
            None
        } else {
            Some(self.file("authority.pem", &target.certificate)?)
        };
        if target.is_mail() {
            let to = target.receivers();
            let message = self.file("message", &letter(target, &host, text))?;
            let account = (target.account.as_str(), target.password.as_str());
            return mail(&Mail {
                server: &target.address,
                account: (!target.account.is_empty()).then_some(account),
                from: &target.from,
                to: &to,
                message: &message,
                authority: authority.as_deref(),
                user: Some(ALERTS),
            });
        }
        let content = json!({ "text": format!("Qubefabric on {host}\n{text}") });
        let content = self.file("message", &content.to_string())?;
        let status = qf_curl::send(
            &Request {
                address: &target.address,
                proof: Proof::None,
                accept: "*/*",
                to: &self.0.join("answer"),
                limit: LIMIT,
                send: Some((&content, "application/json")),
                authority: authority.as_deref(),
                user: Some(ALERTS),
                patience: USUAL_PATIENCE,
            },
            |_| {},
        )?;
        if (200..300).contains(&status) {
            return Ok(());
        }
        let text = format!("it answered with status {status}");
        Err(Failure::new(ErrorCode::Denied, text))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        match fs::remove_dir_all(&self.0) {
            Err(error) if error.kind() != ErrorKind::NotFound => {
                eprintln!("cannot remove {}: {error}", self.0.display());
            }
            _ => {}
        }
    }
}

/// A whole mail with its head.
fn letter(target: &Target, host: &str, text: &str) -> String {
    let host: String = host.chars().filter(char::is_ascii_graphic).collect();
    let first = text.lines().next().unwrap_or_default();
    // Only what every mail program can read, and no further lines.
    let subject: String = first
        .chars()
        .filter(|&c| c == ' ' || c.is_ascii_graphic())
        .take(120)
        .collect();
    let time = now();
    let head = [
        format!("From: Qubefabric <{}>", target.from),
        format!("To: {}", target.receivers().join(", ")),
        format!("Subject: [{host}] {subject}"),
        format!("Date: {}", mail_date(time)),
        "Auto-Submitted: auto-generated".to_owned(),
        "MIME-Version: 1.0".to_owned(),
        "Content-Type: text/plain; charset=utf-8".to_owned(),
        "Content-Transfer-Encoding: 8bit".to_owned(),
    ];
    let body = text.lines().collect::<Vec<_>>().join("\r\n");
    format!("{}\r\n\r\n{body}\r\n", head.join("\r\n"))
}

/// For example `31 Dec 2026 10:08:46 +0000`.
fn mail_date(time: u64) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let text = date(time);
    let (day, clock) = text.split_once(' ').unwrap_or_default();
    let mut parts = day.split('-');
    let (year, month) = (
        parts.next(),
        parts.next().and_then(|month| month.parse().ok()),
    );
    let month = month.and_then(|month: usize| MONTHS.get(month.wrapping_sub(1)));
    format!(
        "{} {} {} {clock} +0000",
        parts.next().unwrap_or_default(),
        month.unwrap_or(&""),
        year.unwrap_or_default()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_letter_has_a_head_and_a_body() {
        let target = Target {
            address: "smtps://mail.example.org".to_owned(),
            from: "server@example.org".to_owned(),
            to: "kim@example.org".to_owned(),
            account: String::new(),
            password: String::new(),
            certificate: String::new(),
            ..Target::default()
        };
        let letter = letter(&target, "one", "PROBLEM: ünusual\nPROBLEM: more");
        assert!(letter.contains("\r\nSubject: [one] PROBLEM: nusual\r\n"));
        assert!(letter.ends_with("\r\n\r\nPROBLEM: ünusual\r\nPROBLEM: more\r\n"));
        assert_eq!(mail_date(0), "01 Jan 1970 00:00:00 +0000");
    }
}
