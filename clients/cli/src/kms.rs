//! Commands about the key management service.

use qf_protocol::{Command, Order};
use qf_types::Failure;

use crate::command::{Action, Draft, unknown};
use crate::{read, terminal};

const EXAMPLES: &str = "For example:
  qf kms set --address https://kms.example.org:8200 --certificate kms.pem --key server-1
  qf kms set --provider aws --region eu-central-1 --account <access key> --key alias/server-1
  qf kms set --provider azure --address https://<name>.vault.azure.net --tenant <tenant> \\
      --account <application> --key server-1
  qf kms set --provider google --account-file access.json --key projects/<project>/\\
      locations/<place>/keyRings/<ring>/cryptoKeys/<key>
  qf kms set --provider ovh --address https://<region>.okms.ovh.net --domain <OKMS ID> \\
      --account <client ID> --key <key ID>";

/// A connection as it was written. The names of files still stand for what is in them.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Connect {
    provider: String,
    address: String,
    certificate: Option<String>,
    key: String,
    realm: String,
    account: String,
    file: Option<String>,
}

/// Commands that begin with `qf kms`.
pub fn kms(words: &[&str]) -> Action {
    match words {
        ["status"] => Action::Ask(Command::Kms),
        ["certificate"] => Action::Ask(Command::KmsCertificate),
        ["set", options @ ..] => match read_options(options) {
            Some(connect) => Action::Change(Draft::SetKms(Box::new(connect))),
            None => Action::Refuse(format!("please say where the KMS is. {EXAMPLES}")),
        },
        _ => unknown(),
    }
}

fn read_options(options: &[&str]) -> Option<Connect> {
    let mut connect = Connect::default();
    for pair in options.chunks(2) {
        let [name, value] = pair else { return None };
        let value = (*value).to_owned();
        let place = match *name {
            "--provider" => &mut connect.provider,
            "--address" => &mut connect.address,
            "--key" => &mut connect.key,
            "--region" | "--tenant" | "--namespace" | "--domain" => &mut connect.realm,
            "--account" | "--sign-in" => &mut connect.account,
            "--certificate" if connect.certificate.is_none() => {
                connect.certificate = Some(value);
                continue;
            }
            "--account-file" if connect.file.is_none() => {
                connect.file = Some(value);
                continue;
            }
            _ => return None,
        };
        if !place.is_empty() {
            return None;
        }
        *place = value;
    }
    let own = matches!(connect.provider.as_str(), "" | "openbao");
    let complete = !own || connect.certificate.is_some() && !connect.address.is_empty();
    (complete && !connect.key.is_empty()).then_some(connect)
}

impl Connect {
    /// The order, with the content of the files. Asks for a secret that is missing.
    pub fn complete(self) -> Result<Order, Failure> {
        let secret = match (&self.file, self.provider.as_str()) {
            (Some(file), _) => read(file, "file of the account")?,
            (None, "aws" | "azure" | "ovh") => {
                let what = if self.provider == "ovh" && self.account.is_empty() {
                    "Token of the user"
                } else {
                    "Secret of the account"
                };
                terminal::secret(&format!("{what} (empty: the one from before): "))?
            }
            _ => String::new(),
        };
        let authority = match &self.certificate {
            Some(file) => read(file, "certificate of the KMS")?,
            None => String::new(),
        };
        Ok(Order::SetKms {
            provider: self.provider,
            address: self.address,
            authority,
            key: self.key,
            realm: self.realm,
            account: self.account,
            secret,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_provider_can_be_named() {
        let understood = |text: &str| {
            let words: Vec<&str> = text.split(' ').collect();
            matches!(kms(&words), Action::Change(Draft::SetKms(_)))
        };
        for text in [
            "set --address https://k --certificate k.pem --key one",
            "set --address https://k --certificate k.pem --key two/one --namespace a --sign-in b",
            "set --provider aws --region eu-central-1 --account A --key alias/one",
            "set --provider azure --address https://k --tenant t --account a --key one",
            "set --provider google --account-file a.json --key projects/a",
            "set --provider ovh --address https://k --domain d --account a --key one",
            "set --provider ovh --address https://k --domain d --key one",
        ] {
            assert!(understood(text), "{text}");
        }
        for text in [
            "set --address https://k",
            "set --address https://k --key one",
            "set --provider aws --region a --tenant b --key one",
            "set --provider aws --key",
            "set --key one --key two",
        ] {
            assert!(!understood(text), "{text}");
        }
    }
}
