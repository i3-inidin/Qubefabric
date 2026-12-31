//! Brings one Cube back from a backup, or everything that is missing here.

use std::path::PathBuf;

use qf_backup::{Blocks, CubeCopy, Name, Pair, Place, Private, Sheet, VolumeCopy};
use qf_capability::Site;
use qf_crypto::PublicKey;
use qf_kms::Wrapped;
use qf_quorum::{State as Confirmed, read};
use qf_runtime::{Cube, Manifest, adopt};
use qf_supply::Trust;
use qf_types::{ErrorCode, Failure, Id, OrFail, date};
use qf_volume::{Keys, Volume, bring_back};

use super::work::{Progress, purpose};
use super::{JOB, plan};
use crate::kms::Vault;
use crate::proof::Proof;
use crate::{connections, internet, keys, ports, removal, secrets, sites};

/// A backup that was opened, and what of it is wanted.
struct Chosen {
    sheet: Sheet,
    private: Option<Private>,
    cubes: Vec<CubeCopy>,
    images: PathBuf,
    blocks: Blocks,
    host: String,
}

/// What comes back, for people.
pub(super) fn name(words: &[&str]) -> String {
    let when = Name::parse(words[0]).map(|name| date(name.begun()));
    let when = when.unwrap_or_else(|_| words[0].to_owned());
    match words.get(1) {
        Some(cube) => format!("the return of cube {cube} as of {when}"),
        None => format!("the return of everything that is missing, as of {when}"),
    }
}

/// Changes with everything that would be lost.
pub(super) fn revision(cube: Option<&str>) -> Result<String, Failure> {
    let state = read()?;
    let mut text = format!("{}/{}/{}", state.host, state.epoch, state.revision);
    if let Some(cube) = cube {
        let cube = crate::cube(cube)?;
        let present = removal::revision(&cube).unwrap_or_else(|_| "none".to_owned());
        text.push_str(&format!(" {present}"));
    }
    Ok(text)
}

/// Lets a process of its own do it.
pub(super) fn begin(words: &[&str]) -> Result<String, Failure> {
    JOB.begin(words, &[])?;
    Ok("it is being brought back".to_owned())
}

fn choose(name: &Name, cube: Option<&str>) -> Result<Chosen, Failure> {
    let place = Place::new(&plan::expect()?.folder);
    let open = |key: &Wrapped| Vault.open(key, &purpose(name));
    let about = place.about(name)?;
    let (sheet, private) = place.read(name, &open)?;
    let one = cube.map(|cube| Id::parse(cube).or_fail(ErrorCode::Invalid, "name of the Cube"));
    let one = one.transpose()?;
    let is_wanted = |copy: &&CubeCopy| match &one {
        Some(one) => copy.name == *one,
        // What is there already stays as it is.
        None => !Cube::new(copy.name.clone()).exists(),
    };
    let cubes: Vec<CubeCopy> = sheet.cubes.iter().filter(is_wanted).cloned().collect();
    if let (Some(one), true) = (&one, cubes.is_empty()) {
        let text = format!("there is no cube {one} in this backup");
        return Err(Failure::new(ErrorCode::Invalid, text));
    }
    Ok(Chosen {
        images: place.images(name),
        blocks: place.blocks(name),
        host: about.host,
        sheet,
        private,
        cubes,
    })
}

impl Chosen {
    /// Whether a rule about these Cubes comes back as well.
    fn concerns(&self, cubes: &[&Id]) -> bool {
        let mut names = self.cubes.iter().map(|copy| &copy.name);
        names.any(|name| cubes.contains(&name))
    }

    fn pair(&self, site: &Site) -> Option<&Pair> {
        self.private.as_ref()?.certificates.get(&site.name)
    }

    /// Keys that are needed for the images but not trusted here.
    fn keys(&self) -> Result<Vec<PublicKey>, Failure> {
        let trusted = keys::trust()?;
        let mut needed: Vec<PublicKey> = Vec::new();
        for copy in &self.cubes {
            let image = Manifest::parse(copy.manifest.as_bytes())?.image;
            if trusted.approve(&self.images, &image).is_ok() {
                continue;
            }
            for pem in &self.sheet.image_keys {
                let key = PublicKey::from_pem(pem.as_bytes())?;
                let alone = Trust::new(vec![key.clone()]);
                let approves = alone.approve(&self.images, &image).is_ok();
                let listed = needed
                    .iter()
                    .any(|other| other.fingerprint() == key.fingerprint());
                if approves && !listed {
                    needed.push(key);
                }
            }
        }
        Ok(needed)
    }

    /// Secrets that these Cubes use: those that come back, those that stay, and
    /// those that somebody has to store again.
    fn secrets(&self) -> Result<[Vec<String>; 3], Failure> {
        let [mut back, mut stay, mut missing] = [const { Vec::new() }; 3];
        for copy in &self.cubes {
            for one in Manifest::parse(copy.manifest.as_bytes())?.secrets {
                let kept = self.private.as_ref();
                let list = if secrets::exists(&one.name)? {
                    &mut stay
                } else if kept.is_some_and(|private| private.secrets.contains_key(&one.name)) {
                    &mut back
                } else {
                    &mut missing
                };
                if !list.contains(&one.name) {
                    list.push(one.name);
                }
            }
        }
        Ok([back, stay, missing])
    }
}

/// Says what would come back, and what would be lost for it.
pub(super) fn preview(name: &Name, cube: Option<&str>) -> Result<String, Failure> {
    let chosen = choose(name, cube)?;
    let mut lines = vec![format!(
        "Bring back {} as of {}, from {}",
        cube.map_or_else(
            || "everything that is missing here".to_owned(),
            |cube| format!("cube {cube}")
        ),
        date(name.begun()),
        chosen.host
    )];
    for copy in &chosen.cubes {
        let here = Cube::new(copy.name.clone());
        if here.is_wanted() {
            let text = format!("cube {0} is supposed to run. Stop it first", copy.name);
            return Err(Failure::new(ErrorCode::Conflict, text));
        }
        let state = if here.exists() {
            "replaces the present one"
        } else {
            "is not there at the moment"
        };
        lines.push(format!("Cube      {} {state}", copy.name));
        for volume in &copy.volumes {
            let volume = open_volume(copy, volume)?;
            // Better to find out now than after an hour.
            volume.check_key(&Vault)?;
            lines.push(match Volume::find(&copy.name, &volume.name)? {
                Some(_) => format!(
                    "Lost      everything in its volume {} that was written since then",
                    volume.name
                ),
                None => format!(
                    "Volume    {}, {} MiB, with its data",
                    volume.name,
                    volume.size_mib()
                ),
            });
        }
    }
    for key in chosen.keys()? {
        lines.push(format!(
            "Trust     images signed by {} are accepted from now on",
            key.fingerprint()
        ));
    }
    let [back, stay, missing] = chosen.secrets()?;
    if !back.is_empty() {
        lines.push(format!("Secrets   {} come back", back.join(", ")));
    }
    if !stay.is_empty() {
        lines.push(format!(
            "Secrets   {} stay as they are here now",
            stay.join(", ")
        ));
    }
    if !missing.is_empty() {
        lines.push(format!(
            "Missing   the secrets {}. They are not in the backup, please store them first",
            missing.join(", ")
        ));
    }
    for rule in rules(&chosen, &read()?) {
        lines.push(format!("Permitted {}", rule.text));
    }
    for site in &chosen.sheet.sites {
        if chosen.concerns(&[&site.cube]) && chosen.pair(site).is_none() {
            lines.push(format!(
                "Missing   the certificate of the website {}. Publish it again afterwards",
                site.name
            ));
        }
    }
    if chosen.private.is_none() {
        lines.push(
            "WARNING   this backup was made without a KMS. Nothing would show if somebody has\n\
             \u{20}         changed it"
                .to_owned(),
        );
    }
    let effect = "Effect    Cubes that were supposed to run then are started by themselves";
    lines.push(effect.to_owned());
    Ok(lines.join("\n"))
}

fn open_volume(copy: &CubeCopy, volume: &VolumeCopy) -> Result<Volume, Failure> {
    Volume::from_about(copy.name.clone(), volume.name.clone(), &volume.about)
}

/// Brings everything back. What does not work with a permission is only
/// mentioned: the data is there, and a person can permit it again.
pub(super) fn carry_out(words: &[&str], progress: &mut Progress) -> Result<String, Failure> {
    let name = Name::parse(words[0])?;
    let chosen = choose(&name, words.get(1).copied())?;
    for key in chosen.keys()? {
        keys::add(&key)?;
    }
    let [back, _, missing] = chosen.secrets()?;
    if !missing.is_empty() {
        let text = format!(
            "these secrets have to be stored first: {}",
            missing.join(", ")
        );
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    for name in back {
        let kept = chosen.private.as_ref();
        if let Some(secret) = kept.and_then(|private| private.secrets.get(&name)) {
            secrets::set(&name, secret.as_bytes())?;
        }
    }
    let trust = keys::trust()?;
    // Everything is in place when the Cubes start.
    let mut hints = Vec::new();
    for rule in rules(&chosen, &read()?) {
        hints.extend((rule.permit)().err().map(|failure| failure.to_string()));
    }
    for copy in &chosen.cubes {
        progress.say(format!("cube {}", copy.name))?;
        let manifest = Manifest::parse(copy.manifest.as_bytes())?;
        let cube = Cube::new(copy.name.clone());
        adopt(
            &cube,
            &manifest,
            &chosen.images,
            &trust,
            copy.wanted,
            || {
                for part in &copy.volumes {
                    let volume = open_volume(copy, part)?;
                    let what = format!("volume {} of cube {}", volume.name, copy.name);
                    bring_back(&volume, &Vault, |file| {
                        let mut step = |bytes| progress.step(bytes, &what);
                        chosen.blocks.bring(&part.map, file, &mut step)
                    })?;
                }
                Ok(())
            },
        )?;
    }
    let names: Vec<&str> = chosen.cubes.iter().map(|copy| copy.name.as_str()).collect();
    let mut text = if names.is_empty() {
        "nothing was missing".to_owned()
    } else {
        format!("{} came back", names.join(", "))
    };
    for hint in hints {
        text.push_str(&format!(". Not permitted again: {hint}"));
    }
    Ok(text)
}

/// Something that was permitted then and is not now.
struct Rule<'a> {
    text: String,
    permit: Box<dyn Fn() -> Result<String, Failure> + 'a>,
}

fn rules<'a>(chosen: &'a Chosen, now: &Confirmed) -> Vec<Rule<'a>> {
    let sheet = &chosen.sheet;
    let mut rules: Vec<Rule<'a>> = Vec::new();
    for rule in &sheet.connections {
        if chosen.concerns(&[&rule.from, &rule.to]) && !now.connections.contains(rule) {
            rules.push(Rule {
                text: rule.to_string(),
                permit: Box::new(move || connections::allow(rule)),
            });
        }
    }
    for exit in &sheet.exits {
        if chosen.concerns(&[&exit.from]) && !now.exits.contains(exit) {
            rules.push(Rule {
                text: exit.to_string(),
                permit: Box::new(move || internet::allow(exit)),
            });
        }
    }
    for entry in &sheet.entries {
        let taken = now.entries.iter().any(|other| other.port == entry.port);
        if chosen.concerns(&[&entry.cube]) && !taken {
            rules.push(Rule {
                text: entry.to_string(),
                permit: Box::new(move || ports::open(entry)),
            });
        }
    }
    for site in &sheet.sites {
        let taken = now.sites.iter().any(|other| other.name == site.name);
        let concerns = chosen.concerns(&[&site.cube]);
        // Without its certificate it has to be published anew.
        if let (true, false, Some(pair)) = (concerns, taken, chosen.pair(site)) {
            rules.push(Rule {
                text: format!("the website {site}"),
                permit: Box::new(move || sites::add(site, &Proof::from_backup(pair))),
            });
        }
    }
    rules
}
