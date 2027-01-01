//! What of each Cube belongs into a backup.

use std::fs;
use std::io::ErrorKind;

use qf_runtime::Cube;
use qf_types::{ErrorCode, Failure, Id, OrFail};
use serde::{Deserialize, Serialize};

use super::plan::{file, keep_file};

/// A decision of a person.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Scope {
    /// Everything, with its volumes.
    #[default]
    Everything,
    /// Its settings and its image, but no volumes.
    Settings,
    /// Nothing.
    Nothing,
}

impl Scope {
    fn parse(text: &str) -> Result<Self, Failure> {
        serde_json::from_value(text.into()).map_err(|_| {
            let text = "please choose: everything, settings or nothing";
            Failure::new(ErrorCode::Invalid, text)
        })
    }

    const fn words(self) -> &'static str {
        match self {
            Self::Everything => "with its settings, image and volumes",
            Self::Settings => "with its settings and its image, without volumes",
            Self::Nothing => "not at all",
        }
    }
}

fn name(cube: &Id) -> String {
    format!("scope-{cube}.json")
}

/// What was decided for this Cube.
pub fn of(cube: &Id) -> Result<Scope, Failure> {
    let what = "what belongs into a backup";
    match fs::read(file(&name(cube))) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Scope::default()),
        data => {
            let data = data.or_fail(ErrorCode::Unavailable, what)?;
            serde_json::from_slice(&data).or_fail(ErrorCode::UnknownOutcome, what)
        }
    }
}

/// The Cube is gone.
pub fn forget(cube: &Id) {
    let _ = fs::remove_file(file(&name(cube)));
}

pub(super) fn revision(cube: &str) -> Result<String, Failure> {
    Ok(of(crate::cube(cube)?.name())?.words().to_owned())
}

pub(super) fn preview(cube: &str, scope: &str) -> Result<String, Failure> {
    let (cube, scope) = (crate::cube(cube)?, Scope::parse(scope)?);
    expect(&cube)?;
    let warning = match scope {
        Scope::Everything => "",
        Scope::Settings => "\nWARNING   nobody can bring back the data in its volumes",
        Scope::Nothing => "\nWARNING   nobody can bring it back if it is lost",
    };
    Ok(format!(
        "Back up   cube {} {}\n\
         So far    {}\n\
         From      the next backup on. Those that exist stay as they are{warning}",
        cube.name(),
        scope.words(),
        of(cube.name())?.words()
    ))
}

pub(super) fn set(cube: &str, scope: &str) -> Result<String, Failure> {
    let (cube, scope) = (crate::cube(cube)?, Scope::parse(scope)?);
    expect(&cube)?;
    keep_file(&name(cube.name()), &scope)?;
    Ok(format!(
        "cube {} is backed up {}",
        cube.name(),
        scope.words()
    ))
}

fn expect(cube: &Cube) -> Result<(), Failure> {
    if cube.exists() {
        return Ok(());
    }
    let text = format!("there is no cube {}", cube.name());
    Err(Failure::new(ErrorCode::Invalid, text))
}

/// Cubes that are left out, and those without their volumes.
pub(super) fn exceptions() -> Result<(Vec<String>, Vec<String>), Failure> {
    let (mut without, mut settings) = (Vec::new(), Vec::new());
    for cube in Cube::all()? {
        match of(cube.name())? {
            Scope::Everything => {}
            Scope::Settings => settings.push(cube.name().to_string()),
            Scope::Nothing => without.push(cube.name().to_string()),
        }
    }
    Ok((without, settings))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_words_count() {
        assert_eq!(Scope::parse("settings").unwrap(), Scope::Settings);
        assert!(Scope::parse("some").is_err());
    }
}
