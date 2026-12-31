//! The key with which this server signs images that a person has accepted in it.
//!
//! It is created when it is needed for the first time, and hidden as well as this
//! server can. Whoever wants to keep it elsewhere signs images on another
//! computer, see `qf image sign`.

use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;

use qf_crypto::{Fingerprint, SigningKey};
use qf_service::store;
use qf_types::{ErrorCode, Failure, OrFail};
use serde::{Deserialize, Serialize};

use crate::hidden::Hidden;
use crate::{keys, library};

const WHAT: &str = "key of this server for images";

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Stored {
    /// Its short name. The key itself takes the security chip to open.
    name: String,
    key: Hidden,
}

/// The name of the key, if there is one.
pub fn name() -> Result<Option<Fingerprint>, Failure> {
    let stored = load()?;
    stored
        .map(|stored| Fingerprint::parse(&stored.name))
        .transpose()
}

/// Whether images signed with it are accepted.
pub fn is_trusted() -> Result<bool, Failure> {
    let Some(name) = name()? else {
        return Ok(false);
    };
    let trust = keys::trust()?;
    Ok(trust.keys().iter().any(|key| key.fingerprint() == name))
}

/// The key. It is created and trusted if that has not happened yet.
pub fn key() -> Result<SigningKey, Failure> {
    let key = match load()? {
        Some(stored) => SigningKey::from_pem(&stored.key.open()?)?,
        None => create()?,
    };
    if !is_trusted()? {
        keys::add(&key.public()?)?;
    }
    Ok(key)
}

fn create() -> Result<SigningKey, Failure> {
    let key = SigningKey::generate()?;
    let stored = Stored {
        name: key.public()?.fingerprint().to_string(),
        key: Hidden::new(&key.to_pem()?)?,
    };
    let data = serde_json::to_vec(&stored).or_fail(ErrorCode::Invalid, WHAT)?;
    store(&file(), &data).or_fail(ErrorCode::Unavailable, WHAT)?;
    Ok(key)
}

fn load() -> Result<Option<Stored>, Failure> {
    match fs::read(file()) {
        Ok(data) => serde_json::from_slice(&data)
            .map(Some)
            .or_fail(ErrorCode::Invalid, WHAT),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).or_fail(ErrorCode::Unavailable, WHAT),
    }
}

fn file() -> PathBuf {
    library::place().join("key.json")
}
