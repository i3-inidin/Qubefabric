//! Secrets that administrators give to Cubes, such as passwords.
//!
//! Each one lies in a file of its own, hidden as well as this server can. Its
//! content is never shown again. A Cube only gets those that its manifest names.

use std::collections::BTreeMap;
use std::fs::{self, DirBuilder};
use std::io::ErrorKind;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

use qf_runtime::{Cube, Manifest, Safe, manifests_in_use};
use qf_service::{DATA, store};
use qf_types::{ErrorCode, Failure, Id, OrFail, date, now};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::hidden::Hidden;
use crate::kms::Vault;

/// More does not fit into a variable of a program.
const LARGEST: usize = 64 * 1024;
const WHAT: &str = "cannot read the secret";

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Stored {
    /// Random, so that every change is noticed.
    version: String,
    changed: u64,
    content: Hidden,
}

impl Safe for Vault {
    fn secret(&self, name: &Id) -> Result<String, Failure> {
        let content = expect(name)?.content.open()?;
        String::from_utf8(content).or_fail(ErrorCode::Invalid, WHAT)
    }
}

/// Fails if the manifest names a secret that does not exist.
pub fn needed(manifest: &Manifest) -> Result<(), Failure> {
    for one in &manifest.secrets {
        expect(&parse(&one.name)?)?;
    }
    Ok(())
}

/// Changes with every new content.
pub fn revision(name: &str) -> Result<String, Failure> {
    Ok(load(&parse(name)?)?.map_or_else(|| "none".to_owned(), |stored| stored.version))
}

/// Says what storing a secret means. It never contains the secret itself.
pub fn preview_set(name: &str, content: &[u8]) -> Result<String, Failure> {
    let name = parse(name)?;
    check(content)?;
    let Some(before) = load(&name)? else {
        return Ok(format!(
            "Store     the new secret {name}, {} characters\n\
             Effect    no Cube gets it until its settings name it",
            length(content)
        ));
    };
    let users = users(&name)?;
    let users = if users.is_empty() {
        "no Cube uses it at the moment".to_owned()
    } else {
        format!("{} get it with their next start", users.join(", "))
    };
    Ok(format!(
        "Replace   the secret {name}, {} characters\n\
         Before    set on {}, that content is lost\n\
         Effect    {users}",
        length(content),
        date(before.changed)
    ))
}

/// Stores a secret.
pub fn set(name: &str, content: &[u8]) -> Result<String, Failure> {
    let name = parse(name)?;
    check(content)?;
    let stored = Stored {
        version: qf_crypto::random_name()?,
        changed: now(),
        content: Hidden::new(content)?,
    };
    let data = serde_json::to_vec(&stored).or_fail(ErrorCode::Invalid, "secret")?;
    let mut folder = DirBuilder::new();
    let created = folder.recursive(true).mode(0o700).create(place());
    created
        .and_then(|()| store(&file(&name), &data))
        .or_fail(ErrorCode::Unavailable, "cannot store the secret")?;
    Ok(format!("the secret {name} is stored"))
}

/// Says what removing a secret means.
pub fn preview_remove(name: &str) -> Result<String, Failure> {
    let name = unused(name)?;
    Ok(format!(
        "Delete    the secret {name}\n\
         Effect    its content is lost for good. No Cube uses it at the moment"
    ))
}

/// Removes a secret.
pub fn remove(name: &str) -> Result<String, Failure> {
    let name = unused(name)?;
    fs::remove_file(file(&name)).or_fail(ErrorCode::Unavailable, "cannot delete the secret")?;
    Ok(format!("the secret {name} was deleted"))
}

/// Lists all secrets for people.
pub fn list() -> Result<String, Failure> {
    let mut lines = Vec::new();
    for name in names()? {
        let users = match users(&name)? {
            users if users.is_empty() => "used by no Cube".to_owned(),
            users => format!("used by {}", users.join(", ")),
        };
        let changed = date(expect(&name)?.changed);
        lines.push(format!("{:<20} set on {changed}, {users}", name.as_str()));
    }
    if lines.is_empty() {
        lines.push("there are no secrets".to_owned());
    }
    Ok(lines.join("\n"))
}

/// The same as data. A damaged one does not hide the others.
pub fn data() -> Result<Vec<Value>, Failure> {
    let names = names()?.into_iter();
    names
        .map(|name| {
            let changed = load(&name).ok().flatten().map(|stored| stored.changed);
            let users = users(&name)?;
            Ok(json!({ "name": name.as_str(), "changed": changed, "cubes": users }))
        })
        .collect()
}

/// Names and contents of all secrets, for a backup.
pub fn all() -> Result<BTreeMap<String, String>, Failure> {
    let names = names()?.into_iter();
    names
        .map(|name| Ok((name.to_string(), Vault.secret(&name)?)))
        .collect()
}

/// Whether there is a secret of this name.
pub fn exists(name: &str) -> Result<bool, Failure> {
    Ok(load(&parse(name)?)?.is_some())
}

fn names() -> Result<Vec<Id>, Failure> {
    let entries = match fs::read_dir(place()) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        entries => entries.or_fail(ErrorCode::Unavailable, "cannot list the secrets")?,
    };
    let mut names: Vec<Id> = entries
        .filter_map(|entry| {
            let name = entry.ok()?.file_name().into_string().ok()?;
            Id::parse(name.strip_suffix(".json")?).ok()
        })
        .collect();
    names.sort();
    Ok(names)
}

/// Cubes that run with this secret or would be started with it.
fn users(name: &Id) -> Result<Vec<String>, Failure> {
    let uses = |manifest: &Manifest| {
        let mut secrets = manifest.secrets.iter();
        secrets.any(|one| one.name == name.as_str())
    };
    let cubes = Cube::all()?.into_iter();
    let mut users: Vec<String> = cubes
        .filter(|cube| manifests_in_use(cube).iter().any(uses))
        .map(|cube| cube.name().to_string())
        .collect();
    users.sort();
    Ok(users)
}

fn unused(name: &str) -> Result<Id, Failure> {
    let name = parse(name)?;
    expect(&name)?;
    let users = users(&name)?;
    if users.is_empty() {
        return Ok(name);
    }
    let text = format!(
        "{} still uses the secret {name}. Change its settings first, or delete the Cube",
        users.join(", ")
    );
    Err(Failure::new(ErrorCode::Conflict, text))
}

fn check(content: &[u8]) -> Result<(), Failure> {
    let text = match std::str::from_utf8(content) {
        Err(_) => "a secret must be text",
        Ok("") => "the secret is empty",
        Ok(text) if text.contains('\0') => "a secret must not contain a zero byte",
        Ok(text) if text.len() > LARGEST => "a secret can have 64 KiB at most",
        Ok(_) => return Ok(()),
    };
    Err(Failure::new(ErrorCode::Invalid, text))
}

fn length(content: &[u8]) -> usize {
    String::from_utf8_lossy(content).chars().count()
}

fn expect(name: &Id) -> Result<Stored, Failure> {
    load(name)?.ok_or_else(|| {
        let text = format!("there is no secret {name}. To create it: qf secret set {name}");
        Failure::new(ErrorCode::Invalid, text)
    })
}

fn load(name: &Id) -> Result<Option<Stored>, Failure> {
    match fs::read(file(name)) {
        Ok(data) => serde_json::from_slice(&data)
            .map(Some)
            .or_fail(ErrorCode::Invalid, WHAT),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).or_fail(ErrorCode::Unavailable, WHAT),
    }
}

fn parse(name: &str) -> Result<Id, Failure> {
    Id::parse(name).or_fail(ErrorCode::Invalid, "name of a secret")
}

fn place() -> PathBuf {
    Path::new(DATA).join("secrets")
}

fn file(name: &Id) -> PathBuf {
    place().join(format!("{name}.json"))
}
