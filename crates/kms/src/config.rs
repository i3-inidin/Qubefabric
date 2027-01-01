//! Where the KMS is and how to recognize it.

use openssl::x509::X509;
use qf_types::{ErrorCode, Failure, OrFail};
use serde::{Deserialize, Serialize};

/// Who runs the KMS. Each speaks a language of its own.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    /// `OpenBao`, and servers that speak the same language.
    #[default]
    OpenBao,
    /// AWS KMS.
    Aws,
    /// Azure Key Vault.
    Azure,
    /// Google Cloud KMS.
    Google,
    /// `OVHcloud` KMS.
    Ovh,
}

impl Provider {
    /// How people call it.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::OpenBao => "OpenBao",
            Self::Aws => "AWS KMS",
            Self::Azure => "Azure Key Vault",
            Self::Google => "Google Cloud KMS",
            Self::Ovh => "OVHcloud KMS",
        }
    }

    /// Whether the server gets a secret for its access. Otherwise it proves itself
    /// with a certificate of its own.
    #[must_use]
    pub const fn needs_secret(self) -> bool {
        !matches!(self, Self::OpenBao)
    }

    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// A KMS and the key to be used there. Contains no secret.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Kms {
    /// Who runs it.
    #[serde(default, skip_serializing_if = "Provider::is_default")]
    pub provider: Provider,
    /// For example `https://kms.example.org:8200`.
    pub address: String,
    /// Certificates in PEM form. Only a server certificate issued by one of them
    /// is accepted. For the providers on the internet it may be empty: then the
    /// authorities known to the system count.
    pub authority: String,
    /// Name of the key in the KMS that wraps the volume keys.
    pub key: String,
    /// The part of the KMS that it belongs to: a namespace of `OpenBao`, a region
    /// of AWS, a tenant of Azure, a domain of `OVHcloud`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub realm: String,
    /// Who the server is there: the path for signing in at `OpenBao`, an access
    /// key of AWS, an application of Azure, a service account of `OVHcloud`. There it is
    /// empty if the token of a local user is used.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub account: String,
}

impl Kms {
    /// Adds the address of providers that have the same one for everybody.
    #[must_use]
    pub fn complete(mut self) -> Self {
        if self.address.is_empty() {
            self.address = match self.provider {
                Provider::Aws if self.realm.starts_with("cn-") => {
                    format!("https://kms.{}.amazonaws.com.cn", self.realm)
                }
                Provider::Aws => format!("https://kms.{}.amazonaws.com", self.realm),
                Provider::Google => "https://cloudkms.googleapis.com".to_owned(),
                Provider::OpenBao | Provider::Azure | Provider::Ovh => String::new(),
            };
        }
        self
    }

    /// Checks all fields.
    ///
    /// # Errors
    ///
    /// Says what is wrong.
    pub fn check(&self) -> Result<(), Failure> {
        let (.., path) = split(&self.address)?;
        if !path.is_empty() {
            return Err(wrong_address());
        }
        if self.provider == Provider::OpenBao || !self.authority.is_empty() {
            anchors(&self.authority)?;
        }
        let word = |text: &str, more: &[u8]| {
            let plain = |byte: u8| byte.is_ascii_alphanumeric() || more.contains(&byte);
            !text.is_empty() && text.len() <= 512 && text.bytes().all(plain)
        };
        let path = |text: &str| text.split('/').all(|part| word(part, b"-_"));
        let (key, realm, account) = (&self.key, &self.realm, &self.account);
        let problem = match self.provider {
            Provider::OpenBao if !path(key) => {
                "the name of the key may only contain letters, digits, - and _, with the path \
                 of the engine and / before it if that is not transit"
            }
            Provider::OpenBao if !(realm.is_empty() || path(realm)) => {
                "the namespace may only contain letters, digits, -, _ and /"
            }
            Provider::OpenBao if !(account.is_empty() || path(account)) => {
                "the path for signing in may only contain letters, digits, -, _ and /"
            }
            Provider::Aws if !word(key, b"-_/:") => {
                "the key is its ARN, its ID, or an alias like alias/server-1"
            }
            Provider::Aws if !word(realm, b"-") => "a region is needed, like eu-central-1",
            Provider::Aws if !word(account, b"") => "the ID of an access key is needed",
            Provider::Azure if !word(key, b"-") => {
                "the name of the key may only contain letters, digits and -"
            }
            Provider::Azure if self.sign_in().is_err() => {
                "the ID of the tenant is needed, or the whole address for signing in"
            }
            Provider::Azure if !word(account, b"-") => "the ID of the application is needed",
            Provider::Google if !(key.starts_with("projects/") && word(key, b"-_/.:")) => {
                "the key looks like projects/<project>/locations/<place>/keyRings/<ring>/\
                 cryptoKeys/<key>"
            }
            Provider::Google if !(realm.is_empty() && account.is_empty()) => {
                "the file of the service account says everything about the access"
            }
            Provider::Ovh if !word(realm, b"-") => "the ID of the OKMS domain is needed",
            Provider::Ovh if !word(key, b"-") => "the ID of the key is needed, not its name",
            Provider::Ovh if !(account.is_empty() || word(account, b"-_./:")) => {
                "the client ID of the service account is needed, or nothing for a token"
            }
            _ => return Ok(()),
        };
        Err(Failure::new(ErrorCode::Invalid, problem))
    }

    /// Where a service account of `OVHcloud` signs in, and its client ID. None if there is
    /// a token instead. Customers in other parts of the world sign in elsewhere: then the
    /// name of that place stands before the ID, as in `ca.ovh.com/<ID>`.
    pub(crate) fn service_account(&self) -> Option<(&str, &str)> {
        if self.account.is_empty() {
            return None;
        }
        let usual = if self.address.ends_with(".ovh.us") {
            "us.ovhcloud.com"
        } else {
            "www.ovh.com"
        };
        let account = self.account.as_str();
        Some(account.split_once('/').unwrap_or((usual, account)))
    }

    /// Where an application signs in at Azure.
    pub(crate) fn sign_in(&self) -> Result<String, Failure> {
        let address = if self.realm.starts_with("https://") {
            self.realm.clone()
        } else {
            format!("https://login.microsoftonline.com/{}", self.realm)
        };
        let (.., path) = split(&address)?;
        if path.len() < 2 {
            return Err(wrong_address());
        }
        Ok(address)
    }
}

fn wrong_address() -> Failure {
    let text = "the address must look like https://kms.example.org:8200";
    Failure::new(ErrorCode::Invalid, text)
}

/// Host, port and the path behind them.
pub fn split(address: &str) -> Result<(&str, u16, &str), Failure> {
    let wrong = wrong_address;
    let rest = address.strip_prefix("https://").ok_or_else(wrong)?;
    let (rest, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    // An IPv6 address stands in brackets.
    let (host, port) = match rest.strip_prefix('[') {
        Some(rest) => {
            let (host, port) = rest.split_once(']').ok_or_else(wrong)?;
            (host, port.strip_prefix(':'))
        }
        None => rest
            .split_once(':')
            .map_or((rest, None), |(host, port)| (host, Some(port))),
    };
    let plain = |byte: u8, more: &[u8]| byte.is_ascii_alphanumeric() || more.contains(&byte);
    if host.is_empty()
        || !host.bytes().all(|byte| plain(byte, b".-:"))
        || !path.bytes().all(|byte| plain(byte, b".-_/"))
    {
        return Err(wrong());
    }
    let port = port.map_or(Ok(443), str::parse).map_err(|_| wrong())?;
    Ok((host, port, path))
}

/// The certificates in this text.
pub fn anchors(authority: &str) -> Result<Vec<X509>, Failure> {
    let found = X509::stack_from_pem(authority.as_bytes());
    let found = found.or_fail(ErrorCode::Invalid, "certificate of the KMS")?;
    if found.is_empty() {
        let text = "the file contains no certificate";
        return Err(Failure::new(ErrorCode::Invalid, text));
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_protected_addresses_are_accepted() {
        for (address, wanted) in [
            ("https://kms.example:8200", ("kms.example", 8200, "")),
            ("https://192.0.2.1", ("192.0.2.1", 443, "")),
            ("https://[2001:db8::1]:8200", ("2001:db8::1", 8200, "")),
            ("https://kms.example/path", ("kms.example", 443, "/path")),
        ] {
            assert_eq!(split(address).unwrap(), wanted);
        }
        for wrong in [
            "http://kms.example:8200",
            "kms.example",
            "https://",
            "https://kms.example:port",
            "https://name@kms.example",
            "https://kms.example\r\nX: 1",
            "https://kms.example/a?b",
        ] {
            assert!(split(wrong).is_err(), "{wrong}");
        }
    }

    fn kms(provider: Provider, [address, key, realm, account]: [&str; 4]) -> Kms {
        Kms {
            provider,
            address: address.to_owned(),
            authority: String::new(),
            key: key.to_owned(),
            realm: realm.to_owned(),
            account: account.to_owned(),
        }
        .complete()
    }

    #[test]
    fn every_provider_has_rules_of_its_own() {
        let aws = kms(Provider::Aws, ["", "alias/one", "eu-central-1", "AKIA1"]);
        assert_eq!(aws.address, "https://kms.eu-central-1.amazonaws.com");
        assert!(aws.check().is_ok());
        let vault = "https://one.vault.azure.net";
        let azure = kms(Provider::Azure, [vault, "one", "0a-1b", "2c-3d"]);
        assert!(azure.check().is_ok());
        let sign_in = azure.sign_in().unwrap();
        assert_eq!(sign_in, "https://login.microsoftonline.com/0a-1b");
        let key = "projects/p/locations/europe-west3/keyRings/r/cryptoKeys/k";
        assert!(kms(Provider::Google, ["", key, "", ""]).check().is_ok());
        let domain = "https://eu-west-rbx.okms.ovh.net";
        for (account, place) in [
            ("", None),
            ("EU.0a1b", Some(("www.ovh.com", "EU.0a1b"))),
            ("ca.ovh.com/CA.0a", Some(("ca.ovh.com", "CA.0a"))),
        ] {
            let ovh = kms(Provider::Ovh, [domain, "0a-1b", "2c-3d", account]);
            assert!(ovh.check().is_ok(), "{account}");
            assert_eq!(ovh.service_account(), place);
        }
        for wrong in [
            // One's own KMS is only trusted with its certificate.
            kms(Provider::OpenBao, ["https://kms.example", "one", "", ""]),
            kms(Provider::Aws, ["", "one", "", "AKIA1"]),
            kms(Provider::Aws, ["", "one", "eu-central-1", ""]),
            kms(Provider::Azure, [vault, "one", "", "2c-3d"]),
            kms(Provider::Azure, ["", "one", "0a-1b", "2c-3d"]),
            kms(Provider::Google, ["", "one", "", ""]),
            kms(Provider::Ovh, ["", "0a-1b", "2c-3d", ""]),
            kms(Provider::Ovh, [domain, "0a-1b", "", ""]),
            kms(Provider::Ovh, [domain, "my key", "2c-3d", ""]),
            kms(Provider::Ovh, [domain, "0a-1b", "2c-3d", "a b"]),
            kms(Provider::Google, ["https://a.example/b", key, "", ""]),
        ] {
            assert!(wrong.check().is_err(), "accepted {wrong:?}");
        }
    }

    #[test]
    fn what_was_stored_before_there_were_several_is_still_understood() {
        let text = r#"{"address":"https://kms.example","authority":"","key":"one"}"#;
        let kms: Kms = serde_json::from_str(text).unwrap();
        assert_eq!(kms.provider, Provider::OpenBao);
        assert_eq!(serde_json::to_string(&kms).unwrap(), text);
    }
}
