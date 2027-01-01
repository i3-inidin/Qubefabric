//! Writes one Cube into a folder, so that another server can take it over.
//!
//! In contrast to a backup, no KMS is needed to open it: a passphrase protects the
//! keys of its volumes and its secrets.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use qf_backup::{About, CubeCopy, Holder, Name, Place, Private, Seal, Sheet};
use qf_crypto::bytes::text as in_text;
use qf_quorum::read;
use qf_runtime::{Cube, Manifest, copy_image, manifest};
use qf_types::{ErrorCode, Failure, Id, OrFail, date, now};
use qf_volume::Volume;
use serde_json::{Value, json};

use super::work::{MIB, Progress, volumes};
use crate::keys::trust;
use crate::kms::Vault;
use crate::{root, secrets, usage};

/// Short ones can be guessed by whoever has the folder.
const SHORTEST: usize = 12;
const PLACE: &str = "exports";

/// Checks a passphrase that was newly chosen.
fn expect_good(passphrase: &[u8]) -> Result<(), Failure> {
    if std::str::from_utf8(passphrase).is_ok_and(|text| text.chars().count() >= SHORTEST) {
        return Ok(());
    }
    let text = format!("the passphrase needs at least {SHORTEST} characters");
    Err(Failure::new(ErrorCode::Invalid, text))
}

/// Folder of an export.
pub(super) fn folder(name: &str) -> Result<PathBuf, Failure> {
    let name = Id::parse(name).or_fail(ErrorCode::Invalid, "name of the export")?;
    root::inside(&format!("{PLACE}/{name}"))
}

/// The only backup in it.
pub(super) fn open(name: &str) -> Result<(Place, Name, About), Failure> {
    let place = Place::new(&folder(name)?);
    let found = place.list().ok().and_then(|all| all.into_iter().next());
    let (backup, about) = found.ok_or_else(|| {
        let text = format!("there is no complete export {name}");
        Failure::new(ErrorCode::Invalid, text)
    })?;
    Ok((place, backup, about))
}

/// All of them with what is in them.
pub(super) fn list() -> Result<Vec<(String, About)>, Failure> {
    let entries = fs::read_dir(root::folder()?.join(PLACE));
    let names = entries.into_iter().flatten().flatten();
    let names = names.filter_map(|entry| entry.file_name().into_string().ok());
    let mut all: Vec<(String, About)> = names
        .filter_map(|name| {
            let (_, _, about) = open(&name).ok()?;
            Some((name, about))
        })
        .collect();
    all.sort_by_key(|(_, about)| std::cmp::Reverse(about.ended));
    Ok(all)
}

/// The same as data.
pub(super) fn data() -> Result<Value, Failure> {
    let all = list()?.into_iter().map(|(name, about)| {
        let mut data = json!(about);
        data["name"] = name.into();
        data
    });
    Ok(all.collect())
}

pub(super) fn preview(cube: &str, passphrase: &[u8]) -> Result<String, Failure> {
    let cube = crate::cube(cube)?;
    let wanted = Manifest::parse(manifest(&cube)?.as_bytes())?;
    expect_good(passphrase)?;
    let name = cube.name();
    let place = root::inside(PLACE)?;
    let mut text = format!(
        "Export    cube {name} with its settings, its image, its volumes and its secrets\n\
         Into      a new folder in {}",
        place.display()
    );
    for volume in Volume::of(name)? {
        let size = volume.size_mib();
        text.push_str(&format!("\nVolume    {}, {size} MiB", volume.name));
    }
    if !wanted.secrets.is_empty() {
        let names: Vec<&str> = wanted.secrets.iter().map(|one| one.name.as_str()).collect();
        text.push_str(&format!("\nSecrets   {}", names.join(", ")));
    }
    Ok(format!(
        "{text}\n\
         Effect    the Cube keeps running. A program that writes to its volume waits meanwhile\n\
         Not       its permissions and websites. They are decided on the other server\n\
         WARNING   whoever has the folder and the passphrase can read everything. No KMS can\n\
         \u{20}         take that back. Without the passphrase, nobody can open it"
    ))
}

/// Does the work, in a process of its own.
pub(super) fn carry_out(
    cube: &str,
    passphrase: &[u8],
    progress: &mut Progress,
) -> Result<String, Failure> {
    expect_good(passphrase)?;
    let cube = crate::cube(cube)?;
    let time: String = date(now()).chars().filter(char::is_ascii_digit).collect();
    let export = format!("{}-{time}", cube.name());
    let folder = folder(&export)?;
    root::create(&folder)?;
    let result = write(&cube, &Place::new(&folder), passphrase, progress);
    if result.is_err() {
        // Half of it helps nobody.
        let _ = fs::remove_dir_all(&folder);
    }
    result.map(|mib| {
        let place = folder.display();
        format!(
            "cube {} is in {place}, {mib} MiB from its volumes",
            cube.name()
        )
    })
}

fn write(
    cube: &Cube,
    place: &Place,
    passphrase: &[u8],
    progress: &mut Progress,
) -> Result<u64, Failure> {
    place.prepare()?;
    let state = read()?;
    let server = Id::parse(&state.host).or_fail(ErrorCode::UnknownOutcome, "name of the server")?;
    let name = Name::new(server, now());
    let copy = CubeCopy {
        name: cube.name().clone(),
        manifest: manifest(cube)?,
        wanted: cube.is_wanted(),
        volumes: volumes(
            cube.name(),
            &root::folder()?,
            &place.blocks(&name),
            progress,
        )?,
    };
    let wanted = Manifest::parse(copy.manifest.as_bytes())?;
    progress.say("the image".to_owned())?;
    copy_image(&wanted, &trust()?, &place.images(&name))?;
    let mut private = Private::default();
    for volume in &copy.volumes {
        let volume = Volume::from_about(copy.name.clone(), volume.name.clone(), &volume.about)?;
        let key = in_text(&volume.secret_key(&Vault)?);
        private.volumes.insert(volume.name.to_string(), key);
    }
    let used = |name: &String| wanted.secrets.iter().any(|one| one.name == *name);
    let secrets: BTreeMap<String, String> = secrets::all()?;
    private.secrets = secrets.into_iter().filter(|(name, _)| used(name)).collect();
    let filled = copy.volumes.iter().map(|volume| volume.map.filled());
    let filled_mib = filled.sum::<u64>().div_ceil(MIB);
    let about = About {
        host: usage::host(),
        ended: now(),
        cubes: vec![copy.name.to_string()],
        filled_mib,
        private: true,
    };
    let sheet = Sheet {
        cubes: vec![copy],
        connections: Vec::new(),
        exits: Vec::new(),
        entries: Vec::new(),
        sites: Vec::new(),
        image_keys: state.image_keys,
    };
    let seal = |key: &[u8]| Holder::with_passphrase(key, passphrase);
    place.store(&name, &about, &sheet, Some((&private, &seal as &Seal<'_>)))?;
    Ok(filled_mib)
}

pub(super) fn preview_delete(name: &str) -> Result<String, Failure> {
    let (_, _, about) = open(name)?;
    Ok(format!(
        "Delete    the export {name} of cube {}, made on {}\n\
         Effect    the Cube itself stays as it is, here and elsewhere",
        about.cubes.join(", "),
        date(about.ended)
    ))
}

pub(super) fn delete(name: &str) -> Result<String, Failure> {
    open(name)?;
    fs::remove_dir_all(folder(name)?)
        .or_fail(ErrorCode::Unavailable, "cannot delete the export")?;
    Ok(format!("the export {name} is deleted"))
}
