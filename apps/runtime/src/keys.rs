//! The keys whose images this server accepts.

use qf_crypto::{Fingerprint, PublicKey};
use qf_quorum::{Change, State, change, read};
use qf_supply::Trust;
use qf_types::{ErrorCode, Failure, OrFail};

/// The accepted keys, as confirmed by the local authority.
pub fn trust() -> Result<Trust, Failure> {
    read()?.keys().map(Trust::new)
}

/// Accepts a key.
pub fn add(key: &PublicKey) -> Result<(), Failure> {
    let pem = String::from_utf8(key.to_pem()?).or_fail(ErrorCode::Invalid, "key")?;
    change(Change::TrustKey(pem)).map(|_: State| ())
}

/// No longer accepts a key.
pub fn remove(name: &Fingerprint) -> Result<(), Failure> {
    change(Change::DistrustKey(name.to_string())).map(|_: State| ())
}

/// Says what accepting a key means.
pub fn preview_trust(key: &PublicKey) -> Result<String, Failure> {
    let name = key.fingerprint();
    if names()?.contains(&name) {
        let text = format!("the key {name} is trusted already");
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    Ok(format!(
        "Trust     key {name}\nEffect    every image signed with it may be started here"
    ))
}

/// Says what no longer accepting a key means.
pub fn preview_distrust(name: &Fingerprint) -> Result<String, Failure> {
    let names = names()?;
    if !names.contains(name) {
        let text = format!("the key {name} is not trusted here");
        return Err(Failure::new(ErrorCode::Invalid, text));
    }
    let others = names.len() - 1;
    Ok(format!(
        "Distrust  key {name}\n\
         Effect    images signed only with it no longer start, running Cubes continue\n\
         Remaining {others} other trusted keys"
    ))
}

/// Lists the accepted keys.
pub fn list() -> Result<String, Failure> {
    let names: Vec<String> = names()?.iter().map(ToString::to_string).collect();
    Ok(if names.is_empty() {
        "no key is trusted, no image can be started".to_owned()
    } else {
        names.join("\n")
    })
}

fn names() -> Result<Vec<Fingerprint>, Failure> {
    Ok(trust()?
        .keys()
        .iter().map(PublicKey::fingerprint).collect())
}
