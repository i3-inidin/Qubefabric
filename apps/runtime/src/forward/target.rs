//! Who gets the logs.

use std::fs::{self, DirBuilder};
use std::io::ErrorKind;
use std::os::unix::fs::DirBuilderExt;

use qf_crypto::Certificate;
use qf_curl::{Proof, Request, USUAL_PATIENCE};
use qf_service::ALERTS;
use qf_types::{ErrorCode, Failure, OrFail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::collect::Batch;
use super::{file, shape};
use crate::alerts::Folder;
use crate::care::save;
use crate::hidden::Hidden;

const WHAT: &str = "the receiver of logs";
/// Nobody reads the answer.
const LIMIT: u64 = 1024 * 1024;

/// How the other side wants to have them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Form {
    /// One JSON object in each line.
    Lines,
    /// As `OpenTelemetry` defines it, as JSON over HTTP.
    Otlp,
}

/// A web address and what it gets.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Target {
    /// Begins with `https://`.
    address: String,
    form: Form,
    /// Name there. With a password but without a name, that is a token.
    account: String,
    password: String,
    /// Certificate of the other side in PEM form, if the system does not know it.
    certificate: String,
    /// Whether it gets the audit.
    pub(super) audit: bool,
    /// Whether it gets what Cubes write.
    pub(super) output: bool,
}

impl Target {
    /// Reads and checks what comes with an order.
    pub(super) fn parse(data: &[u8]) -> Result<Self, Failure> {
        let what = "please choose one of these forms: otlp, lines";
        let target: Self = serde_json::from_slice(data).or_fail(ErrorCode::Invalid, what)?;
        target.check()?;
        Ok(target)
    }

    fn check(&self) -> Result<(), Failure> {
        let invalid = |text: &str| Err(Failure::new(ErrorCode::Invalid, text));
        let rest = self.address.strip_prefix("https://");
        let odd = |c: char| c.is_whitespace() || c.is_control();
        if self.address.len() > 2000
            || self.address.contains(odd)
            || rest.is_none_or(|rest| rest.is_empty() || rest.starts_with('/'))
        {
            return invalid("please give a full address that begins with https://");
        }
        if !self.audit && !self.output {
            return invalid("please choose the audit, the output of Cubes, or both");
        }
        if self.account.contains(':') || (!self.account.is_empty() && self.password.is_empty()) {
            return invalid("an account needs a name without a colon and a password");
        }
        if !self.certificate.is_empty() {
            Certificate::from_pem(self.certificate.as_bytes())?;
        }
        Ok(())
    }

    /// For people. The rest of the address can be a secret.
    pub(super) fn about(&self) -> String {
        let (_, rest) = self.address.split_once("://").unwrap_or_default();
        let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
        let host = host.rsplit('@').next().unwrap_or_default();
        format!("https://{host}")
    }

    /// What it gets, for people.
    fn content(&self) -> &'static str {
        match (self.audit, self.output) {
            (true, true) => "the audit and the output of all Cubes",
            (true, false) => "the audit",
            _ => "the output of all Cubes",
        }
    }

    pub(super) fn data(&self) -> Value {
        json!({
            "about": self.about(),
            "form": self.form,
            "audit": self.audit,
            "output": self.output,
        })
    }

    pub(super) fn store(&self) -> Result<(), Failure> {
        let mut folder = DirBuilder::new();
        let created = folder.recursive(true).mode(0o700).create(file(""));
        created.or_fail(ErrorCode::Unavailable, WHAT)?;
        let data = serde_json::to_vec(self).or_fail(ErrorCode::Invalid, WHAT)?;
        save(&file("target.json"), &Hidden::new(&data)?)
    }

    /// Sends this and waits until the other side has accepted it.
    pub(super) fn send(&self, batch: &Batch) -> Result<(), Failure> {
        let folder = Folder::create()?;
        let (content, kind) = match self.form {
            Form::Lines => (shape::lines(batch), "application/x-ndjson"),
            Form::Otlp => (shape::otlp(batch), "application/json"),
        };
        let content = folder.file("message", &content)?;
        let authority = if self.certificate.is_empty() {
            None
        } else {
            Some(folder.file("authority.pem", &self.certificate)?)
        };
        let proof = match (self.account.as_str(), self.password.as_str()) {
            ("", "") => Proof::None,
            ("", token) => Proof::Token(token),
            (account, password) => Proof::Account(account, password),
        };
        let status = qf_curl::send(
            &Request {
                address: &self.address,
                proof,
                accept: "*/*",
                to: &folder.place("answer"),
                limit: LIMIT,
                send: Some((&content, kind)),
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

/// Whoever gets them at present.
pub(super) fn load() -> Result<Option<Target>, Failure> {
    let data = match fs::read(file("target.json")) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        data => data.or_fail(ErrorCode::Unavailable, WHAT)?,
    };
    let hidden: Hidden = serde_json::from_slice(&data).or_fail(ErrorCode::UnknownOutcome, WHAT)?;
    let target = serde_json::from_slice(&hidden.open()?);
    target.or_fail(ErrorCode::UnknownOutcome, WHAT).map(Some)
}

/// Says what the choice means.
pub(super) fn preview(new: &Target) -> Result<String, Failure> {
    let before = load()?.map_or_else(|| "nobody".to_owned(), |target| target.about());
    let form = match new.form {
        Form::Lines => "JSON, one entry in each line",
        Form::Otlp => "OpenTelemetry, as JSON",
    };
    let secret = if new.output {
        "\nWARNING   what programs write can contain personal data and secrets. All of it goes\n\
         \u{20}         there"
    } else {
        ""
    };
    Ok(format!(
        "Send      {} to {}\n\
         As        {form}, always encrypted on the way\n\
         Before    {before}\n\
         Begins    with everything that is still there, and goes on every few seconds\n\
         If not    what cannot be sent is tried again. The audit waits for that. The output of\n\
         \u{20}         a Cube is lost once newer output has taken its place{secret}",
        new.content(),
        new.about()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(change: impl Fn(&mut Value)) -> Result<Target, Failure> {
        let mut data = json!({
            "address": "https://name:secret@logs.example.org/v1/logs",
            "form": "otlp",
            "account": "",
            "password": "",
            "certificate": "",
            "audit": true,
            "output": false,
        });
        change(&mut data);
        Target::parse(data.to_string().as_bytes())
    }

    #[test]
    fn a_receiver_is_checked_and_its_secrets_are_not_shown() {
        assert_eq!(target(|_| {}).unwrap().about(), "https://logs.example.org");
        assert!(target(|data| data["address"] = "http://logs.example.org".into()).is_err());
        assert!(target(|data| data["form"] = "pigeon".into()).is_err());
        assert!(target(|data| data["audit"] = false.into()).is_err());
        assert!(target(|data| data["account"] = "kim".into()).is_err());
        assert!(target(|data| data["password"] = "token".into()).is_ok());
    }
}
