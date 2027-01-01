//! Certificates of websites as they are stored. Their private keys are hidden as
//! well as this server can.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::Duration;

use qf_backup::Pair;
use qf_crypto::{Certificate, digest};
use qf_service::{DATA, store};
use qf_types::{ErrorCode, Failure, OrFail, date};
use serde::{Deserialize, Serialize};

use crate::certificates;
use crate::hidden::Hidden;

/// How often the security chip is asked again if it is busy.
const ATTEMPTS: u32 = 5;

/// A certificate with its private key, in PEM form, as it comes with an order. If
/// both are empty, this server fetches one and renews it by itself.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Proof {
    pub certificate: String,
    pub key: String,
    #[serde(skip)]
    pub automatic: bool,
}

/// The same as it is stored.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Stored {
    /// Empty until the first one was fetched.
    pub certificate: String,
    key: Hidden,
    /// Whether this server renews it.
    #[serde(default)]
    pub automatic: bool,
}

impl Proof {
    /// This server is to fetch one.
    pub fn to_be_fetched() -> Self {
        Self {
            certificate: String::new(),
            key: String::new(),
            automatic: true,
        }
    }

    /// Reads and checks it for this name.
    pub fn parse(data: &[u8], name: &str) -> Result<Self, Failure> {
        let mut proof: Self =
            serde_json::from_slice(data).or_fail(ErrorCode::Invalid, "certificate")?;
        if proof.certificate.is_empty() && proof.key.is_empty() {
            proof.automatic = true;
            return Ok(proof);
        }
        proof.check(name)?;
        Ok(proof)
    }

    /// Fails if visitors of this website would not accept it.
    pub fn check(&self, name: &str) -> Result<(), Failure> {
        let certificate = Certificate::from_pem(self.certificate.as_bytes())?;
        certificate.check_key(self.key.as_bytes())?;
        if !certificate.covers(name) {
            let text = format!("the certificate is not made for {name}");
            return Err(Failure::new(ErrorCode::Invalid, text));
        }
        let invalid = |text| Err(Failure::new(ErrorCode::Invalid, text));
        match certificate.days_left()? {
            Some(0..) => Ok(()),
            Some(_) => invalid("the certificate has expired"),
            None => invalid("the certificate is not valid yet"),
        }
    }

    /// Takes one from a backup. It may have expired since then, which is better
    /// than none.
    pub fn from_backup(pair: &Pair) -> Self {
        Self {
            certificate: pair.certificate.clone(),
            key: pair.key.clone(),
            automatic: pair.automatic,
        }
    }

    pub fn describe(&self) -> Result<String, Failure> {
        if self.automatic {
            return certificates::describe();
        }
        lifetime(&self.certificate)
    }

    pub fn store(&self, name: &str) -> Result<(), Failure> {
        let what = "cannot store the certificate";
        let stored = match load(name) {
            // Until the first one was fetched, the present one stays.
            Ok(present) if self.automatic && self.certificate.is_empty() => Stored {
                automatic: true,
                ..present
            },
            _ => Stored {
                certificate: self.certificate.clone(),
                key: Hidden::new(self.key.as_bytes())?,
                automatic: self.automatic,
            },
        };
        let data = serde_json::to_vec(&stored).or_fail(ErrorCode::Invalid, what)?;
        store(&file(name), &data).or_fail(ErrorCode::Unavailable, what)
    }
}

/// Names can be longer than a file name may be.
pub fn file(name: &str) -> PathBuf {
    folder().join(digest(name.as_bytes()).hex())
}

pub fn folder() -> PathBuf {
    Path::new(DATA).join("sites")
}

pub fn load(name: &str) -> Result<Stored, Failure> {
    let what = "cannot read the certificate";
    let data = fs::read(file(name)).or_fail(ErrorCode::Unavailable, what)?;
    serde_json::from_slice(&data).or_fail(ErrorCode::UnknownOutcome, what)
}

/// The certificate with its private key, ready for use.
pub fn open(name: &str) -> Result<Pair, Failure> {
    let mut attempts = 0;
    loop {
        attempts += 1;
        let Stored {
            certificate,
            key,
            automatic,
        } = load(name)?;
        let key = match key.open() {
            Err(_) if attempts < ATTEMPTS => {
                sleep(Duration::from_millis(300));
                continue;
            }
            key => String::from_utf8(key?).or_fail(ErrorCode::Invalid, "private key")?,
        };
        return Ok(Pair {
            certificate,
            key,
            automatic,
            visitors: BTreeMap::new(),
        });
    }
}

/// The certificate in a preview. It names no days that are left, because their
/// number may change before the answer.
pub fn lifetime(certificate: &str) -> Result<String, Failure> {
    let certificate = Certificate::from_pem(certificate.as_bytes())?;
    let end = date(certificate.expires()?);
    Ok(format!("from {}, valid until {end}", certificate.issuer()))
}

/// For how many days the certificate of a website is still valid.
pub fn days_left(name: &str) -> Result<i64, Failure> {
    let certificate = Certificate::from_pem(load(name)?.certificate.as_bytes())?;
    Ok(certificate.days_left()?.unwrap_or_default())
}
