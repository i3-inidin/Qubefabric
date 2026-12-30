//! The connection of this server to a key management service.

use std::fs::{self, DirBuilder};
use std::io::ErrorKind;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

use qf_chip::{Chip, seal, unseal};
use qf_crypto::secret::{protect, reveal};
use qf_kms::{Credential, Kms, Wrapped, check};
use qf_service::{DATA, store};
use qf_types::{ErrorCode, Failure, OrFail};
use qf_volume::{Keys, Volume, hold_keys, rewrap};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const ACCESS: &str = "cannot read the access to the KMS";

/// How this server proves itself, as stored on its disk.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
enum Stored {
    /// There is no security chip. Whoever copies this file has the access until
    /// the KMS ends it.
    Plain(#[serde(with = "qf_crypto::bytes")] Vec<u8>),
    /// Only the security chip of this server opens the key it is encrypted with.
    #[serde(rename_all = "camelCase")]
    Sealed {
        #[serde(with = "qf_crypto::bytes")]
        key: Vec<u8>,
        #[serde(with = "qf_crypto::bytes")]
        data: Vec<u8>,
    },
}

/// Wraps and opens the keys of volumes.
pub struct Vault;

impl Keys for Vault {
    fn wrap(&self, key: &[u8], purpose: &str) -> Result<Wrapped, Failure> {
        qf_kms::wrap(&needed()?, &credential()?, key, purpose)
    }

    fn open(&self, wrapped: &Wrapped, purpose: &str) -> Result<Vec<u8>, Failure> {
        let credential = credential()?;
        let failure = match qf_kms::open(wrapped, &credential, purpose) {
            Err(failure) => failure,
            opened => return opened,
        };
        // It may be the same KMS with another certificate or address by now.
        let Some(kms) = current()?.filter(|kms| *kms != wrapped.kms) else {
            return Err(failure);
        };
        let text = wrapped.text.clone();
        qf_kms::open(&Wrapped { kms, text }, &credential, purpose).map_err(|_| failure)
    }
}

fn place(name: &str) -> PathBuf {
    Path::new(DATA).join("kms").join(name)
}

fn keep(name: &str, data: &[u8]) -> Result<(), Failure> {
    let what = "cannot store the connection to the KMS";
    let folder = place("");
    let created = DirBuilder::new().recursive(true).mode(0o700).create(folder);
    created.or_fail(ErrorCode::Unavailable, what)?;
    store(&place(name), data).or_fail(ErrorCode::Unavailable, what)
}

fn read(name: &str, what: &str) -> Result<Option<Vec<u8>>, Failure> {
    match fs::read(place(name)) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        data => data.map(Some).or_fail(ErrorCode::Unavailable, what),
    }
}

/// The KMS for new volumes, if there is one.
fn current() -> Result<Option<Kms>, Failure> {
    let what = "cannot read the connection to the KMS";
    let data = read("current.json", what)?;
    let kms = data.map(|data| serde_json::from_slice(&data));
    kms.transpose().or_fail(ErrorCode::UnknownOutcome, what)
}

/// The KMS for new volumes.
pub fn needed() -> Result<Kms, Failure> {
    current()?.ok_or_else(|| {
        let text = "this server is not connected to a KMS, and volumes need one, see: qf kms set";
        Failure::new(ErrorCode::MissingProof, text)
    })
}

fn stored() -> Result<Option<Stored>, Failure> {
    let data = read("server.json", ACCESS)?;
    let stored = data.map(|data| serde_json::from_slice(&data));
    stored
        .transpose()
        .or_fail(ErrorCode::UnknownOutcome, ACCESS)
}

fn credential() -> Result<Credential, Failure> {
    let text = match stored()? {
        None => return create(),
        Some(Stored::Plain(text)) => text,
        Some(Stored::Sealed { key, data }) => {
            let key = unseal(&mut Chip::device()?, &key)?;
            let key = key.try_into().map_err(|_| ErrorCode::Invalid);
            let key = key.map_err(|code| Failure::new(code, ACCESS))?;
            reveal(&key, &data)?
        }
    };
    Credential::from_pem(&text)
}

fn create() -> Result<Credential, Failure> {
    let credential = Credential::generate()?;
    let text = credential.to_pem()?;
    // Whether the chip may be used was decided at the installation.
    let stored = if qf_quorum::read()?.protected {
        let key = qf_crypto::random_key()?;
        Stored::Sealed {
            key: seal(&mut Chip::device()?, &key)?,
            data: protect(&key, &text)?,
        }
    } else {
        Stored::Plain(text)
    };
    let data = serde_json::to_vec(&stored).or_fail(ErrorCode::Invalid, ACCESS)?;
    keep("server.json", &data)?;
    Ok(credential)
}

/// Replaces an access that nobody can open any more, because the security chip it
/// was bound to is gone. One that works stays as it is.
pub fn repair() -> Result<String, Failure> {
    if matches!(stored(), Ok(None)) {
        return Ok(String::new());
    }
    let Err(failure) = credential() else {
        return Ok(String::new());
    };
    let what = "cannot replace the access to the KMS";
    fs::rename(place("server.json"), place("server.lost.json"))
        .or_fail(ErrorCode::Unavailable, what)?;
    create()?;
    Ok(format!(
        "The access to the KMS could not be opened: {failure}\n\
         A new one was created. No volume can be opened until the KMS accepts it:\n  \
         qf kms certificate"
    ))
}

/// The certificate that the administrator of the KMS has to accept.
pub fn certificate() -> Result<String, Failure> {
    Ok(credential()?.certificate()?.trim_end().to_owned())
}

/// Changes with everything that a new connection depends on.
pub fn revision() -> Result<String, Failure> {
    let data = serde_json::to_vec(&current()?).or_fail(ErrorCode::Invalid, "KMS")?;
    Ok(qf_crypto::digest(&data).to_string())
}

/// Reads the wanted connection.
pub fn parse(data: &[u8]) -> Result<Kms, Failure> {
    let kms: Kms = serde_json::from_slice(data).or_fail(ErrorCode::Invalid, "KMS")?;
    kms.check()?;
    Ok(kms)
}

/// Tries the connection and says what it means.
pub fn preview(kms: &Kms) -> Result<String, Failure> {
    let credential = credential()?;
    check(kms, &credential).map_err(|failure| {
        let hint = "The KMS must accept the certificate of this server, see: qf kms certificate";
        Failure::new(failure.code(), format!("{failure}\n{hint}"))
    })?;
    let volumes = Volume::all()?;
    let before = current()?.map_or_else(
        || "none".to_owned(),
        |kms| format!("key {} in {}", kms.key, kms.address),
    );
    Ok(format!(
        "Connect   this server to the KMS {}\n\
         Key       {} wraps the keys of all volumes\n\
         Before    {before}\n\
         Tested    this server may use it right now\n\
         Volumes   {} are switched over, their data stays as it is. The KMS used\n\
         \u{20}         before must be reachable for that\n\
         Access    {}\n\
         Limit     whoever records the connection cannot open it later with a quantum\n\
         \u{20}         computer. The certificates of both sides do not withstand one\n\
         Yours     operation and backup of the KMS. Without it no volume can be opened.\n\
         \u{20}         If its key is lost, the data of all volumes is lost",
        kms.address,
        kms.key,
        volumes.len(),
        protection()?
    ))
}

fn protection() -> Result<&'static str, Failure> {
    Ok(if matches!(stored()?, Some(Stored::Sealed { .. })) {
        "bound to the security chip of this server"
    } else {
        "lies on the disk, because no security chip is used. Whoever copies it\n\
         \u{20}         has the access until the KMS ends it"
    })
}

/// Uses this KMS from now on, for existing volumes as well.
pub fn set(kms: &Kms) -> Result<String, Failure> {
    let data = serde_json::to_vec_pretty(kms).or_fail(ErrorCode::Invalid, "KMS")?;
    // Until the end, no volume is created that would still use the earlier one.
    let _alone = hold_keys()?;
    keep("current.json", &data)?;
    let (mut done, mut left) = (0, Vec::new());
    for volume in Volume::all()? {
        let name = format!("{} of cube {}", volume.name, volume.cube);
        match rewrap(volume, &Vault) {
            Ok(()) => done += 1,
            Err(failure) => left.push(format!("volume {name}: {failure}")),
        }
    }
    let text = format!(
        "this server uses the KMS {} from now on\nVolumes   {done} switched over",
        kms.address
    );
    if left.is_empty() {
        return Ok(text);
    }
    let text = format!(
        "{text}\nNOT SWITCHED, these still need the KMS used before:\n{}\n\
         Give the same order again once it can be reached",
        left.join("\n")
    );
    Err(Failure::new(ErrorCode::Unavailable, text))
}

/// The connection as data, without trying it.
pub fn connection() -> Result<Option<Value>, Failure> {
    let kms = current()?;
    Ok(kms.map(|kms| json!({ "address": kms.address, "key": kms.key })))
}

/// Says how the connection is doing at this moment.
pub fn status() -> Result<String, Failure> {
    let Some(kms) = current()? else {
        return Ok("not connected to a KMS. Cubes without volumes do not need one".to_owned());
    };
    let state = match check(&kms, &credential()?) {
        Ok(()) => "works".to_owned(),
        Err(failure) => failure.to_string(),
    };
    Ok(format!(
        "KMS       {}\nKey       {}\nState     {state}\nAccess    {}",
        kms.address,
        kms.key,
        protection()?
    ))
}
