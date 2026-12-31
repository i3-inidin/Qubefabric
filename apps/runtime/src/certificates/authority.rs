//! The authority that issues certificates, and the key with which it recognizes
//! this server.

use std::fs::{self, DirBuilder};
use std::io::ErrorKind;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

use qf_crypto::{Certificate, WebKey, digest};
use qf_service::{DATA, store};
use qf_types::{ErrorCode, Failure, OrFail};
use serde::{Deserialize, Serialize};

use crate::hidden::Hidden;

const WHAT: &str = "authority for certificates";
/// The one that is asked if nobody has chosen another one.
const USUAL: &str = "https://acme-v02.api.letsencrypt.org/directory";
const LONGEST: usize = 300;

/// Where certificates come from.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Authority {
    /// Address of its table of contents.
    pub address: String,
    /// Its own certificate in PEM form, if the system does not know it.
    pub trusted: Option<String>,
}

impl Authority {
    fn parse(address: &str, trusted: &[u8]) -> Result<Self, Failure> {
        let address = if address == "default" { USUAL } else { address };
        let plain = |c: char| c.is_ascii_graphic() && !"\"'<>\\^`{|}@".contains(c);
        let host = address.strip_prefix("https://").unwrap_or_default();
        let host = host.split('/').next().unwrap_or_default();
        if host.is_empty() || address.len() > LONGEST || !address.chars().all(plain) {
            let text = "please give the full address of the table of contents, https://...";
            return Err(Failure::new(ErrorCode::Invalid, text));
        }
        let trusted = if trusted.is_empty() {
            None
        } else {
            Certificate::from_pem(trusted)?;
            let text = String::from_utf8(trusted.to_vec());
            Some(text.or_fail(ErrorCode::Invalid, "certificate of the authority")?)
        };
        Ok(Self {
            address: address.to_owned(),
            trusted,
        })
    }
}

/// The present one.
pub fn current() -> Result<Authority, Failure> {
    match fs::read(file("authority.json")) {
        Err(error) if error.kind() == ErrorKind::NotFound => Authority::parse(USUAL, &[]),
        data => {
            let data = data.or_fail(ErrorCode::Unavailable, WHAT)?;
            serde_json::from_slice(&data).or_fail(ErrorCode::UnknownOutcome, WHAT)
        }
    }
}

/// Changes with the choice.
pub fn revision() -> Result<String, Failure> {
    let data = serde_json::to_vec(&current()?).or_fail(ErrorCode::Invalid, WHAT)?;
    Ok(digest(&data).to_string())
}

/// What fetching from it means, for a preview.
pub fn describe() -> Result<String, Failure> {
    let address = current()?.address;
    let terms = if address == USUAL {
        "its terms, see https://letsencrypt.org/repository/"
    } else {
        "its terms"
    };
    Ok(format!(
        "is fetched by this server from\n\
         \u{20}         {address}\n\
         \u{20}         and renewed in time. You accept {terms}.\n\
         \u{20}         The name will be in public lists of certificates"
    ))
}

/// Says what another authority means.
pub fn preview(address: &str, trusted: &[u8]) -> Result<String, Failure> {
    let new = Authority::parse(address, trusted)?;
    let proof = if new.trusted.is_some() {
        "with the certificate that comes with this order"
    } else {
        "with a certificate this server knows already"
    };
    Ok(format!(
        "Ask       {} for certificates from now on\n\
         Before    {}\n\
         It proves itself {proof}\n\
         Effect    the present certificates stay until they are renewed\n\
         Yours     that browsers know this authority, and that you accept its terms",
        new.address,
        current()?.address
    ))
}

/// Uses another authority from now on.
pub fn set(address: &str, trusted: &[u8]) -> Result<String, Failure> {
    let new = Authority::parse(address, trusted)?;
    let data = serde_json::to_vec(&new).or_fail(ErrorCode::Invalid, WHAT)?;
    keep("authority.json", &data)?;
    Ok(format!(
        "certificates come from {} from now on",
        new.address
    ))
}

/// The key with which authorities recognize this server, in PEM form. If it cannot
/// be opened any more, a new account does as well.
pub fn account() -> Result<String, Failure> {
    let stored = fs::read(file("account.json")).ok();
    let hidden = stored.and_then(|data| serde_json::from_slice::<Hidden>(&data).ok());
    let pem = match hidden.map(Hidden::open) {
        Some(Ok(pem)) => pem,
        _ => {
            let pem = WebKey::generate()?.to_pem()?;
            let data = serde_json::to_vec(&Hidden::new(&pem)?).or_fail(ErrorCode::Invalid, WHAT)?;
            keep("account.json", &data)?;
            pem
        }
    };
    String::from_utf8(pem).or_fail(ErrorCode::Invalid, WHAT)
}

fn keep(name: &str, data: &[u8]) -> Result<(), Failure> {
    let mut folder = DirBuilder::new();
    let created = folder.recursive(true).mode(0o700).create(file(""));
    created.or_fail(ErrorCode::Unavailable, WHAT)?;
    store(&file(name), data).or_fail(ErrorCode::Unavailable, WHAT)
}

fn file(name: &str) -> PathBuf {
    Path::new(DATA).join("certificates").join(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_full_and_encrypted_address_is_accepted() {
        let read = |address| Authority::parse(address, &[]).map(|one| one.address);
        assert_eq!(read("default").unwrap(), USUAL);
        assert!(read("https://ca.example.org:9000/acme/directory").is_ok());
        for address in ["http://ca.example.org/", "https://", "ca", "https://a b/"] {
            assert!(read(address).is_err(), "{address}");
        }
        assert!(Authority::parse("default", b"nothing").is_err());
    }
}
