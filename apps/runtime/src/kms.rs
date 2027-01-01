//! The connection of this server to a key management service.

use std::fs::{self, DirBuilder};
use std::io::ErrorKind;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

use qf_kms::{Credential, Kms, Provider, Wrapped, check};
use qf_service::{DATA, store};
use qf_types::{ErrorCode, Failure, OrFail};
use qf_volume::{Keys, Volume, hold_keys, rewrap};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::hidden::Hidden;

const ACCESS: &str = "cannot read the access to the KMS";

/// Wraps and opens the keys of volumes.
pub struct Vault;

impl Keys for Vault {
    fn wrap(&self, key: &[u8], purpose: &str) -> Result<Wrapped, Failure> {
        let kms = needed()?;
        qf_kms::wrap(&kms, &access(&kms)?, key, purpose)
    }

    fn open(&self, wrapped: &Wrapped, purpose: &str) -> Result<Vec<u8>, Failure> {
        let opened =
            access(&wrapped.kms).and_then(|access| qf_kms::open(wrapped, &access, purpose));
        let failure = match opened {
            Err(failure) => failure,
            opened => return opened,
        };
        // It may be the same KMS with another certificate or address by now.
        let Some(kms) = current()?.filter(|kms| *kms != wrapped.kms) else {
            return Err(failure);
        };
        let (access, text) = (access(&kms)?, wrapped.text.clone());
        qf_kms::open(&Wrapped { kms, text }, &access, purpose).map_err(|_| failure)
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
pub fn current() -> Result<Option<Kms>, Failure> {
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

/// How this server proves itself, as stored on its disk.
fn stored() -> Result<Option<Hidden>, Failure> {
    let data = read("server.json", ACCESS)?;
    let stored = data.map(|data| serde_json::from_slice(&data));
    stored
        .transpose()
        .or_fail(ErrorCode::UnknownOutcome, ACCESS)
}

fn credential() -> Result<Credential, Failure> {
    match stored()? {
        None => create(),
        Some(hidden) => Credential::from_pem(&hidden.open()?),
    }
}

fn create() -> Result<Credential, Failure> {
    let credential = Credential::generate()?;
    let hidden = Hidden::new(&credential.to_pem()?)?;
    let data = serde_json::to_vec(&hidden).or_fail(ErrorCode::Invalid, ACCESS)?;
    keep("server.json", &data)?;
    Ok(credential)
}

/// Where the secret for this KMS is stored. One for a KMS used before stays, because
/// old backups may need it.
fn secret_name(kms: &Kms) -> Result<String, Failure> {
    let place = (kms.provider, &kms.address, &kms.realm, &kms.account);
    let place = serde_json::to_vec(&place).or_fail(ErrorCode::Invalid, "KMS")?;
    let digest = qf_crypto::digest_bytes(&place);
    let name: String = digest[..8]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Ok(format!("secret-{name}.json"))
}

/// How this server proves itself to this KMS.
fn access(kms: &Kms) -> Result<Vec<u8>, Failure> {
    if !kms.provider.needs_secret() {
        return credential()?.to_pem();
    }
    let data = read(&secret_name(kms)?, ACCESS)?.ok_or_else(|| {
        let text = format!(
            "this server has no access to {} at {}, connect it again",
            kms.provider.title(),
            kms.address
        );
        Failure::new(ErrorCode::MissingProof, text)
    })?;
    let hidden: Hidden =
        serde_json::from_slice(&data).or_fail(ErrorCode::UnknownOutcome, ACCESS)?;
    hidden.open()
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

/// The wanted connection.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Wanted {
    kms: Kms,
    /// Empty if the server proves itself with its certificate, or to keep the one
    /// that is there.
    secret: String,
}

impl Wanted {
    /// Reads it.
    pub fn parse(data: &[u8]) -> Result<Self, Failure> {
        let mut wanted: Self = serde_json::from_slice(data).or_fail(ErrorCode::Invalid, "KMS")?;
        wanted.kms = wanted.kms.complete();
        wanted.kms.check()?;
        wanted.secret = wanted.secret.trim().to_owned();
        if !wanted.kms.provider.needs_secret() && !wanted.secret.is_empty() {
            let text = "this KMS accepts the certificate of the server, it needs no secret";
            return Err(Failure::new(ErrorCode::Invalid, text));
        }
        Ok(wanted)
    }

    fn access(&self) -> Result<Vec<u8>, Failure> {
        if self.secret.is_empty() {
            access(&self.kms)
        } else {
            Ok(self.secret.clone().into_bytes())
        }
    }
}

/// Tries the connection and says what it means.
pub fn preview(wanted: &Wanted) -> Result<String, Failure> {
    let kms = &wanted.kms;
    check(kms, &wanted.access()?).map_err(|failure| {
        let hint = if kms.provider.needs_secret() {
            "The provider must let this account wrap and open with this key"
        } else {
            "The KMS must accept the certificate of this server, see: qf kms certificate"
        };
        Failure::new(failure.code(), format!("{failure}\n{hint}"))
    })?;
    let volumes = Volume::all()?;
    let before = current()?.map_or_else(
        || "none".to_owned(),
        |kms| format!("key {} in {}", kms.key, kms.address),
    );
    Ok(format!(
        "Connect   this server to the KMS {} ({})\n\
         Key       {} wraps the keys of all volumes\n\
         Before    {before}\n\
         Tested    this server may use it right now\n\
         Volumes   {} are switched over, their data stays as it is. The KMS used\n\
         \u{20}         before must be reachable for that\n\
         Access    {}\n\
         Limit     {}\n\
         Yours     operation and backup of the KMS. Without it no volume can be opened.\n\
         \u{20}         If its key is lost, the data of all volumes is lost",
        kms.address,
        kms.provider.title(),
        kms.key,
        volumes.len(),
        protection(kms)?,
        limit(kms.provider)
    ))
}

/// What the connection does not protect from.
const fn limit(provider: Provider) -> &'static str {
    match provider {
        Provider::OpenBao => {
            "whoever records the connection cannot open it later with a quantum\n\
             \u{20}         computer. The certificates of both sides do not withstand one"
        }
        Provider::Aws | Provider::Google | Provider::Ovh => {
            "the provider decides whether the connection withstands quantum\n\
             \u{20}         computers. Its certificate does not. It could open all keys"
        }
        Provider::Azure => {
            "keys are wrapped with RSA. A quantum computer could open them from a\n\
             \u{20}         stolen disk, without the provider. It could open all keys itself"
        }
    }
}

fn protection(kms: &Kms) -> Result<&'static str, Failure> {
    let sealed = if kms.provider.needs_secret() {
        // It will be hidden like everything else on this server.
        qf_quorum::read()?.protected
    } else {
        stored()?.is_some_and(|hidden| hidden.is_sealed())
    };
    Ok(if sealed {
        "bound to the security chip of this server"
    } else {
        "lies on the disk, because no security chip is used. Whoever copies it\n\
         \u{20}         has the access until the KMS ends it"
    })
}

/// Uses this KMS from now on, for existing volumes as well.
pub fn set(wanted: &Wanted) -> Result<String, Failure> {
    let kms = &wanted.kms;
    let data = serde_json::to_vec_pretty(kms).or_fail(ErrorCode::Invalid, "KMS")?;
    // Until the end, no volume is created that would still use the earlier one.
    let _alone = hold_keys()?;
    if !wanted.secret.is_empty() {
        let hidden = Hidden::new(wanted.secret.as_bytes())?;
        let hidden = serde_json::to_vec(&hidden).or_fail(ErrorCode::Invalid, ACCESS)?;
        keep(&secret_name(kms)?, &hidden)?;
    }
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
    Ok(kms.map(|kms| {
        json!({
            "provider": kms.provider,
            "title": kms.provider.title(),
            "address": kms.address,
            "key": kms.key,
            "realm": kms.realm,
            "account": kms.account
        })
    }))
}

/// Says how the connection is doing at this moment.
pub fn status() -> Result<String, Failure> {
    let Some(kms) = current()? else {
        return Ok("not connected to a KMS. Cubes without volumes do not need one".to_owned());
    };
    let state = match access(&kms).and_then(|access| check(&kms, &access)) {
        Ok(()) => "works".to_owned(),
        Err(failure) => failure.to_string(),
    };
    Ok(format!(
        "KMS       {} ({})\nKey       {}\nState     {state}\nAccess    {}",
        kms.address,
        kms.provider.title(),
        kms.key,
        protection(&kms)?
    ))
}
