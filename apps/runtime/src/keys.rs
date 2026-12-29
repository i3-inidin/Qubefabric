//! The keys whose images this server accepts.

use std::path::PathBuf;

use qf_crypto::{Fingerprint, PublicKey};
use qf_supply::Trust;
use qf_types::{ErrorCode, Failure};

const FOLDER: &str = "/etc/qubefabric-prototype/image-keys";

/// The accepted keys.
pub fn trust() -> Trust {
    Trust::new(PathBuf::from(FOLDER))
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
    let keys = trust().keys()?;
    Ok(keys.iter().map(PublicKey::fingerprint).collect())
}
