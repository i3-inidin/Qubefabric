//! Commands about an identity service elsewhere that vouches for people.

use qf_protocol::{Command, ExternalOrder, Order};
use qf_types::Failure;

use crate::command::{Action, Draft, unknown};
use crate::upkeep::plain;
use crate::{list, read, terminal};

const EXAMPLES: &str = "For example:
  qf external set --issuer https://id.example.org/realms/one --client server-1
  qf external group operators --roles operation,logs
  qf external let-in <their name there> --as kim --roles operation";

/// A connection as it was written.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Connect {
    issuer: String,
    client: String,
    scopes: String,
    claim: String,
    minutes: Option<u64>,
    dated: Option<bool>,
    certificate: Option<String>,
}

/// Commands that begin with `qf external`.
pub fn external(words: &[&str]) -> Action {
    let order = |order| plain(Order::External(order));
    match words {
        ["status"] => Action::Ask(Command::External),
        ["off"] => order(ExternalOrder::EndExternal {}),
        ["set", options @ ..] => match read_options(options) {
            Some(connect) => Action::Change(Draft::SetExternal(Box::new(connect))),
            None => Action::Refuse(format!("please say which service that is. {EXAMPLES}")),
        },
        ["group", group, "off"] => order(ExternalOrder::RemoveGroup {
            group: (*group).to_owned(),
        }),
        ["group", group, "--roles", roles] => order(ExternalOrder::SetGroup {
            group: (*group).to_owned(),
            roles: list(roles),
        }),
        ["let-in", subject, "--as", account] => order(ExternalOrder::LetIn {
            subject: (*subject).to_owned(),
            account: (*account).to_owned(),
            roles: Vec::new(),
        }),
        ["let-in", subject, "--as", account, "--roles", roles] => order(ExternalOrder::LetIn {
            subject: (*subject).to_owned(),
            account: (*account).to_owned(),
            roles: list(roles),
        }),
        ["unlink", account] => order(ExternalOrder::Unlink {
            account: (*account).to_owned(),
        }),
        _ => unknown(),
    }
}

fn read_options(options: &[&str]) -> Option<Connect> {
    let mut connect = Connect::default();
    for pair in options.chunks(2) {
        let [name, value] = pair else { return None };
        let text = (*value).to_owned();
        match *name {
            "--issuer" => connect.issuer = text,
            "--client" => connect.client = text,
            "--scopes" => connect.scopes = text.replace(',', " "),
            "--groups" => connect.claim = text,
            "--minutes" => connect.minutes = Some(value.parse().ok()?),
            "--certificate" => connect.certificate = Some(text),
            "--dated" => {
                connect.dated = Some(match *value {
                    "on" => true,
                    "off" => false,
                    _ => return None,
                });
            }
            _ => return None,
        }
    }
    (!connect.issuer.is_empty() && !connect.client.is_empty()).then_some(connect)
}

impl Connect {
    /// The order. Asks for the secret.
    pub fn complete(self) -> Result<Order, Failure> {
        let authority = match &self.certificate {
            Some(file) => read(file, "certificate of the service")?,
            None => String::new(),
        };
        let question = "Secret of this server there (empty: the one from before, or none): ";
        Ok(Order::External(ExternalOrder::SetExternal {
            issuer: self.issuer,
            client: self.client,
            secret: terminal::secret(question)?,
            scopes: self.scopes,
            claim: self.claim,
            minutes: self.minutes,
            dated: self.dated,
            authority,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_decision_can_be_written() {
        let understood = |text: &str| {
            let words: Vec<&str> = text.split(' ').collect();
            matches!(external(&words), Action::Change(_))
        };
        for text in [
            "set --issuer https://i --client a",
            "set --issuer https://i --client a --scopes openid,groups --groups roles --minutes 30",
            "set --issuer https://i --client a --dated off --certificate i.pem",
            "group operators --roles operation",
            "group operators off",
            "let-in 1234 --as kim",
            "let-in 1234 --as kim --roles operation,logs",
            "unlink kim",
            "off",
        ] {
            assert!(understood(text), "{text}");
        }
        for text in [
            "set --issuer https://i",
            "set --issuer https://i --client a --minutes long",
            "set --issuer https://i --client a --dated maybe",
            "set --issuer https://i --client",
            "group operators",
            "let-in 1234",
        ] {
            assert!(!understood(text), "{text}");
        }
    }
}
