//! Who is told.

use std::fs::{self, DirBuilder};
use std::io::ErrorKind;
use std::os::unix::fs::DirBuilderExt;

use qf_crypto::Certificate;
use qf_types::{ErrorCode, Failure, OrFail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{WHAT, file, write};
use crate::hidden::Hidden;

const LONGEST: usize = 2000;

/// A web address or a mail server.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Target {
    /// `https://` for a web address, `smtps://` or `smtp://` for a mail server.
    pub(super) address: String,
    /// Address of the sender. Only for mail, like the rest.
    pub(super) from: String,
    /// Addresses of those who get it, with commas between them.
    pub(super) to: String,
    /// Name at the mail server, empty if it does not ask for one.
    pub(super) account: String,
    /// Its password.
    pub(super) password: String,
    /// Certificate of the other side in PEM form, if the system does not know it.
    pub(super) certificate: String,
}

impl Target {
    /// Reads and checks what comes with an order.
    pub(super) fn parse(data: &[u8]) -> Result<Self, Failure> {
        let target: Self = serde_json::from_slice(data).or_fail(ErrorCode::Invalid, WHAT)?;
        target.check()?;
        Ok(target)
    }

    fn check(&self) -> Result<(), Failure> {
        let invalid = |text: &str| Err(Failure::new(ErrorCode::Invalid, text));
        let clean = |text: &str| {
            text.len() <= LONGEST && !text.contains(|c: char| c.is_whitespace() || c.is_control())
        };
        let known = ["https://", "smtps://", "smtp://"];
        let rest = known
            .iter()
            .find_map(|kind| self.address.strip_prefix(kind));
        if !clean(&self.address) || rest.is_none_or(|rest| rest.is_empty() || rest.starts_with('/'))
        {
            return invalid(
                "please give a full address: https://... for a web address, or\n\
                 smtps://mail.example.org or smtp://mail.example.org:587 for a mail server",
            );
        }
        if !self.certificate.is_empty() {
            Certificate::from_pem(self.certificate.as_bytes())?;
        }
        if !self.is_mail() {
            if [&self.from, &self.to, &self.account, &self.password]
                .iter()
                .any(|one| !one.is_empty())
            {
                return invalid("a web address needs no sender, receiver or account");
            }
            return Ok(());
        }
        // They become part of the message and of arguments.
        let is_person = |text: &str| {
            let harmless = |c: char| c.is_ascii_graphic() && !"<>(),;:\"\\[]".contains(c);
            let parts = text.split_once('@');
            !text.starts_with('-')
                && text.chars().all(harmless)
                && parts.is_some_and(|(name, place)| !name.is_empty() && !place.is_empty())
        };
        let everybody = self.receivers();
        if !is_person(&self.from) || !everybody.iter().all(|one| is_person(one)) {
            return invalid("sender and receivers look like this: kim@example.org");
        }
        if everybody.len() > 10 {
            return invalid("at most 10 people can be told");
        }
        if self.account.contains(':') || self.account.is_empty() != self.password.is_empty() {
            return invalid("an account at the mail server needs a name and a password");
        }
        Ok(())
    }

    pub(super) fn is_mail(&self) -> bool {
        self.address.starts_with("smtp")
    }

    pub(super) fn receivers(&self) -> Vec<&str> {
        self.to.split(',').map(str::trim).collect()
    }

    /// For people. The rest of a web address is often a secret.
    pub(super) fn about(&self) -> String {
        let place = self.place();
        if self.is_mail() {
            return format!("{} through {place}", self.receivers().join(", "));
        }
        place
    }

    fn place(&self) -> String {
        let (kind, rest) = self.address.split_once("://").unwrap_or_default();
        let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
        // In front of it there could be a name and a password.
        let host = host.rsplit('@').next().unwrap_or_default();
        format!("{kind}://{host}")
    }

    /// For the web interface.
    pub(super) fn data(&self) -> Value {
        json!({ "about": self.about(), "mail": self.is_mail() })
    }

    pub(super) fn store(&self) -> Result<(), Failure> {
        let mut folder = DirBuilder::new();
        let created = folder.recursive(true).mode(0o700).create(file(""));
        created.or_fail(ErrorCode::Unavailable, WHAT)?;
        let data = serde_json::to_vec(self).or_fail(ErrorCode::Invalid, WHAT)?;
        write("target.json", &Hidden::new(&data)?)
    }
}

/// Whoever is told at present.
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
    let form = if new.is_mail() {
        "by mail, always encrypted on the way to the mail server"
    } else {
        "as JSON with the field text, as Slack, Mattermost and others expect it"
    };
    Ok(format!(
        "Tell      {}\n\
         How       {form}\n\
         Before    {before}\n\
         When      a Cube does not run although it is supposed to, a disk fills up, a\n\
         \u{20}         backup or certificate is missing, the gateway fails, or the server was\n\
         \u{20}         started again. Also when that is over\n\
         Contains  the name of this server, names of Cubes and websites, and the reason\n\
         Limit     a server that is off tells nobody. Something outside has to notice that",
        new.about()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(address: &str, from: &str, to: &str) -> Target {
        Target {
            address: address.to_owned(),
            from: from.to_owned(),
            to: to.to_owned(),
            account: String::new(),
            password: String::new(),
            certificate: String::new(),
        }
    }

    #[test]
    fn web_addresses_and_mail_servers_are_told_apart() {
        let web = target("https://hooks.example.org/secret/part", "", "");
        web.check().unwrap();
        assert_eq!(web.about(), "https://hooks.example.org");
        let mail = target(
            "smtps://mail.example.org",
            "a@example.org",
            "b@example.org, c@d",
        );
        mail.check().unwrap();
        assert_eq!(
            mail.about(),
            "b@example.org, c@d through smtps://mail.example.org"
        );
    }

    #[test]
    fn what_makes_no_sense_is_refused() {
        for (address, from, to) in [
            ("http://hooks.example.org/", "", ""),
            ("https://", "", ""),
            ("https://hooks.example.org/ x", "", ""),
            ("https://hooks.example.org/", "a@example.org", ""),
            ("smtps://mail.example.org", "", "b@example.org"),
            ("smtps://mail.example.org", "a@example.org", "b"),
            (
                "smtps://mail.example.org",
                "-a@example.org",
                "b@example.org",
            ),
            ("smtps://mail.example.org", "a@example.org\nBcc: x@y", "b@c"),
        ] {
            assert!(target(address, from, to).check().is_err(), "{address}");
        }
    }
}
