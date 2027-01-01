//! What a manifest gives to the program: variables and secrets.
//!
//! A manifest only names a secret and never contains it. The program finds it as
//! a file in memory and, if wanted, as a variable as well.

use std::collections::BTreeMap;
use std::fs::{self, DirBuilder, File, Permissions};
use std::io::{self, ErrorKind, Write};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt, chown};
use std::path::{Path, PathBuf};

use qf_service::{RUN, store};
use qf_types::{ErrorCode, Failure, Id, OrFail};
use qf_volume::Keys;
use serde::Deserialize;

use crate::cube::Cube;
use crate::manifest::Manifest;
use crate::settings::hand_over;

/// Folder in the Cube with one file for each of its secrets.
pub(crate) const PLACE: &str = "/run/secrets";
const WHAT: &str = "cannot hand the secrets over to the Cube";

/// Has what a Cube needs and no manifest contains.
pub trait Safe: Keys {
    /// The content of a secret.
    ///
    /// # Errors
    ///
    /// Fails if there is no such secret or if it cannot be read.
    fn secret(&self, name: &Id) -> Result<String, Failure>;
}

/// A secret that the program gets.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Use {
    /// Its name on this server.
    pub name: String,
    /// The variable that contains it, if there is to be one.
    #[serde(default)]
    pub variable: Option<String>,
}

/// A secret with its content.
pub(crate) struct Secret {
    name: Id,
    pub(crate) variable: Option<String>,
    pub(crate) value: String,
}

/// Checks variables and the names of secrets.
pub(crate) fn check(environment: &BTreeMap<String, String>, uses: &[Use]) -> Result<(), String> {
    let mut names: Vec<&str> = environment.keys().map(String::as_str).collect();
    for one in uses {
        Id::parse(&one.name).map_err(|reason| format!("name of a secret: {reason}"))?;
        names.extend(one.variable.as_deref());
    }
    for (index, name) in names.iter().enumerate() {
        let clean = |byte: u8| byte.is_ascii_graphic() && byte != b'=';
        if name.is_empty() || !name.bytes().all(clean) {
            return Err(format!("{name:?} cannot be the name of a variable"));
        }
        if names[..index].contains(name) {
            return Err(format!("the variable {name} is set twice"));
        }
    }
    if environment.values().any(|value| value.contains('\0')) {
        return Err("a variable contains a zero byte".to_owned());
    }
    Ok(())
}

/// Gets the content of all secrets that the manifest names.
pub(crate) fn fetch(manifest: &Manifest, safe: &dyn Safe) -> Result<Vec<Secret>, Failure> {
    let uses = manifest.secrets.iter();
    uses.map(|one| {
        let name = Id::parse(&one.name).or_fail(ErrorCode::Invalid, "name of a secret")?;
        Ok(Secret {
            value: safe.secret(&name)?,
            variable: one.variable.clone(),
            name,
        })
    })
    .collect()
}

/// Writes the secrets for one run, readable for the group with this number.
/// Returns their folder if there are any.
pub(crate) fn lay_out(
    cube: &Cube,
    secrets: &[Secret],
    group: u32,
) -> Result<Option<PathBuf>, Failure> {
    remove(cube)?;
    if secrets.is_empty() {
        return Ok(None);
    }
    let folder = folder(cube);
    let write = || {
        if let Some(parent) = folder.parent() {
            DirBuilder::new()
                .recursive(true)
                .mode(0o755)
                .create(parent)?;
        }
        DirBuilder::new().mode(0o700).create(&folder)?;
        for secret in secrets {
            let file = folder.join(secret.name.as_str());
            File::create(&file)?.write_all(secret.value.as_bytes())?;
            hand_over(&file, group)?;
        }
        chown(&folder, Some(0), Some(group))?;
        fs::set_permissions(&folder, Permissions::from_mode(0o750))
    };
    write().or_fail(ErrorCode::Unavailable, WHAT)?;
    Ok(Some(folder))
}

/// Writes the configuration of one run. It contains the secrets that are
/// variables, so it lies in memory as well. Returns where.
pub(crate) fn configure(cube: &Cube, config: &[u8]) -> io::Result<PathBuf> {
    keep_config(cube.name().as_str(), config)
}

/// The same under a name of its own.
pub(crate) fn keep_config(name: &str, config: &[u8]) -> io::Result<PathBuf> {
    let folder = Path::new(RUN).join("config");
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&folder)?;
    let file = folder.join(format!("{name}.json"));
    store(&file, config)?;
    Ok(file)
}

/// Removes everything that was written for a run.
pub(crate) fn remove(cube: &Cube) -> Result<(), Failure> {
    let config = Path::new(RUN)
        .join("config")
        .join(format!("{}.json", cube.name()));
    for result in [fs::remove_dir_all(folder(cube)), fs::remove_file(config)] {
        match result {
            Err(error) if error.kind() != ErrorKind::NotFound => {
                Err(error).or_fail(ErrorCode::Unavailable, "cannot remove the secrets of a run")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn folder(cube: &Cube) -> PathBuf {
    Path::new(RUN).join("secrets").join(cube.name().as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(name: &str, variable: Option<&str>) -> Use {
        Use {
            name: name.to_owned(),
            variable: variable.map(str::to_owned),
        }
    }

    #[test]
    fn every_variable_has_one_source() {
        let environment = BTreeMap::from([("USER".to_owned(), "shop".to_owned())]);
        let good = [one("db", Some("PASSWORD")), one("other", None)];
        assert!(check(&environment, &good).is_ok());
        assert!(check(&environment, &[one("db", Some("USER"))]).is_err());
        assert!(check(&environment, &[one("../db", None)]).is_err());
        for name in ["", "A=B", "A B"] {
            assert!(
                check(&environment, &[one("db", Some(name))]).is_err(),
                "{name}"
            );
        }
        let wrong = BTreeMap::from([("A".to_owned(), "a\0b".to_owned())]);
        assert!(check(&wrong, &[]).is_err());
    }
}
