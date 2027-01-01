//! Who is told.

use std::collections::BTreeMap;
use std::fs::{self, DirBuilder};
use std::io::{self, ErrorKind};
use std::os::unix::fs::DirBuilderExt;

use qf_crypto::Certificate;
use qf_types::{ErrorCode, Failure, Id, OrFail};
use serde::{Deserialize, Serialize};

use super::{WHAT, file, write};
use crate::hidden::Hidden;

const LONGEST: usize = 2000;
/// Name of the first one, if nobody gives one.
const FIRST: &str = "main";
/// What somebody can be interested in, and how the names of problems begin.
const TOPICS: [(&str, &[&str]); 4] = [
    ("cubes", &["cube", "use"]),
    ("care", &["behavior", "weakness", "version", "care"]),
    ("backup", &["backup"]),
    ("internet", &["website", "gateway"]),
];
/// Everything else.
const SERVER: &str = "server";

/// A web address or a mail server.
#[derive(Clone, Default, Serialize, Deserialize)]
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
    /// What it wants to know, with commas between. Empty for everything.
    #[serde(default)]
    pub(super) topics: String,
}

impl Target {
    /// Reads and checks what comes with an order. Without an address, only what it
    /// wants to know changes.
    pub(super) fn parse(name: &str, data: &[u8]) -> Result<(String, Self), Failure> {
        let mut target: Self = serde_json::from_slice(data).or_fail(ErrorCode::Invalid, WHAT)?;
        let name = if name.is_empty() { FIRST } else { name };
        Id::parse(name).or_fail(ErrorCode::Invalid, "the name of a receiver")?;
        let mut others = all()?;
        let present = others.remove(name);
        if let (true, Some(present)) = (target.address.is_empty(), present) {
            target = Self {
                topics: target.topics,
                ..present
            };
        }
        if others.len() >= 10 {
            let text = "there can be at most 10 receivers";
            return Err(Failure::new(ErrorCode::Exhausted, text));
        }
        target.check()?;
        Ok((name.to_owned(), target))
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
        let known = |topic: &&str| *topic == SERVER || TOPICS.iter().any(|(name, _)| name == topic);
        if !self.chosen().iter().all(known) {
            return invalid("topics are: cubes, care, backup, internet, server");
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

    /// The chosen topics, none for all.
    pub(super) fn chosen(&self) -> Vec<&str> {
        let all = self.topics.split(',').map(str::trim);
        all.filter(|topic| !topic.is_empty()).collect()
    }

    /// For people.
    pub(super) fn topics(&self) -> String {
        match self.chosen() {
            all if all.is_empty() => "everything".to_owned(),
            some => some.join(", "),
        }
    }

    /// Whether it wants to know about a problem of this name.
    pub(super) fn wants(&self, problem: &str) -> bool {
        let chosen = self.chosen();
        let kind = problem.split(' ').next().unwrap_or_default();
        let topic = TOPICS.iter().find(|(_, kinds)| kinds.contains(&kind));
        chosen.is_empty() || chosen.contains(&topic.map_or(SERVER, |(name, _)| name))
    }

    pub(super) fn store(&self, name: &str) -> Result<(), Failure> {
        prepare().or_fail(ErrorCode::Unavailable, WHAT)?;
        let data = serde_json::to_vec(self).or_fail(ErrorCode::Invalid, WHAT)?;
        write(&format!("targets/{name}.json"), &Hidden::new(&data)?)
    }
}

/// Creates the folder, which nobody else can read.
pub(super) fn prepare() -> io::Result<()> {
    let mut folder = DirBuilder::new();
    folder.recursive(true).mode(0o700).create(file("targets"))?;
    // An earlier version knew only one receiver.
    match fs::rename(file("target.json"), file("targets/main.json")) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

pub(super) fn remove(name: &str) -> Result<(), Failure> {
    fs::remove_file(file(&format!("targets/{name}.json"))).or_fail(ErrorCode::Unavailable, WHAT)
}

/// Everybody who is told at present, by name.
pub(super) fn all() -> Result<BTreeMap<String, Target>, Failure> {
    let mut found = BTreeMap::new();
    if file("target.json").exists() {
        prepare().or_fail(ErrorCode::Unavailable, WHAT)?;
    }
    let entries = match fs::read_dir(file("targets")) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(found),
        entries => entries.or_fail(ErrorCode::Unavailable, WHAT)?,
    };
    for entry in entries {
        let path = entry.or_fail(ErrorCode::Unavailable, WHAT)?.path();
        // Anything else is a file that is just being written.
        let name = path.file_name().and_then(|name| name.to_str());
        let name = name.and_then(|name| name.strip_suffix(".json"));
        let Some(name) = name.filter(|name| Id::parse(name).is_ok()) else {
            continue;
        };
        let data = fs::read(&path).or_fail(ErrorCode::Unavailable, WHAT)?;
        let hidden: Hidden =
            serde_json::from_slice(&data).or_fail(ErrorCode::UnknownOutcome, WHAT)?;
        let target = serde_json::from_slice(&hidden.open()?);
        let target = target.or_fail(ErrorCode::UnknownOutcome, WHAT)?;
        found.insert(name.to_owned(), target);
    }
    Ok(found)
}

/// Says what the choice means.
pub(super) fn preview(name: &str, new: &Target) -> Result<String, Failure> {
    let mut targets = all()?;
    let before = targets.remove(name);
    let before = before.map_or_else(|| "nobody".to_owned(), |target| target.about());
    let others: Vec<String> = targets.into_keys().collect();
    let others = if others.is_empty() {
        String::new()
    } else {
        format!("\nOthers    {} are still told", others.join(", "))
    };
    let form = if new.is_mail() {
        "by mail, always encrypted on the way to the mail server"
    } else {
        "as JSON with the field text, as Slack, Mattermost and others expect it"
    };
    Ok(format!(
        "Tell      {}\n\
         Name      {name}\n\
         How       {form}\n\
         About     {}\n\
         Before    {before}{others}\n\
         When      a Cube does not run although it is supposed to, a disk fills up, a\n\
         \u{20}         backup or certificate is missing, the gateway fails, or the server was\n\
         \u{20}         started again. Also when that is over\n\
         Contains  the name of this server, names of Cubes and websites, and the reason\n\
         Limit     a server that is off tells nobody. Something outside has to notice that",
        new.about(),
        new.topics()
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
            topics: String::new(),
        }
    }

    #[test]
    fn everybody_hears_of_what_they_want() {
        let mut hook = target("https://hooks.example.org/", "", "");
        assert!(hook.wants("cube web") && hook.wants("disk"));
        hook.topics = "cubes, server".to_owned();
        hook.check().unwrap();
        assert!(hook.wants("cube web") && hook.wants("use web") && hook.wants("restart"));
        assert!(!hook.wants("website one") && !hook.wants("weakness web"));
        hook.topics = "weather".to_owned();
        assert!(hook.check().is_err());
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
