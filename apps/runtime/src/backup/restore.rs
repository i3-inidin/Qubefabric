//! Brings one Cube back from a backup, or everything that is missing here.

use qf_quorum::{State as Confirmed, read};
use qf_runtime::{Cube, Manifest, Measure, adopt, confine};
use qf_storage::is_there;
use qf_types::{ErrorCode, Failure, Id, date};
use qf_volume::{Volume, bring_back};

use super::JOB;
use super::source::{Chosen, Wish};
use super::work::Progress;
use crate::kms::Vault;
use crate::{connections, internet, keys, ports, removal, secrets, sites};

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

/// The partition for a volume that is not here yet. A server without this partition
/// keeps it on its own disk.
fn place(manifest: &Manifest, name: &Id) -> Result<Option<Id>, Failure> {
    let mut all = manifest.volumes.iter();
    let spec = all.find(|spec| spec.name == name.as_str());
    let place = spec.map(|spec| spec.place(manifest.machine.is_some()));
    Ok(place.transpose()?.flatten().filter(is_there))
}

/// Lets a process of its own do it.
pub(super) fn begin(words: &[&str], passphrase: &[u8]) -> Result<String, Failure> {
    JOB.begin(&[&["return-work"][..], words].concat(), passphrase)?;
    Ok("it is being brought back".to_owned())
}

/// Says what would come back, and what would be lost for it.
pub(super) fn preview(words: &[&str], passphrase: &[u8]) -> Result<String, Failure> {
    let wish = Wish::of(words)?;
    let chosen = Chosen::open(&wish, passphrase)?;
    let what = match &wish {
        Wish::Missing(_) => "Bring back everything that is missing here".to_owned(),
        Wish::One(_, cube) => format!("Bring back cube {cube}"),
        Wish::Trial(_, cube, _) => format!("Try out  cube {cube}"),
        Wish::Import(export, _) => format!("Import    {export}"),
    };
    let when = date(chosen.begun);
    let mut lines = vec![format!("{what} as of {when}, from {}", chosen.host)];
    for copy in &chosen.cubes {
        let name = chosen.name(copy);
        let here = Cube::new(name.clone());
        if here.is_wanted() {
            let text = format!("cube {name} is supposed to run. Stop it first");
            return Err(Failure::new(ErrorCode::Conflict, text));
        }
        let state = if here.exists() {
            "replaces the present one"
        } else {
            "is not there at the moment"
        };
        lines.push(format!("Cube      {name} {state}"));
        for part in &copy.volumes {
            // Better to find out now than after an hour.
            let size = chosen.check_volume(copy, part)?;
            lines.push(match Volume::find(name, &part.name)? {
                Some(_) => format!(
                    "Lost      everything in its volume {} that was written since then",
                    part.name
                ),
                None => format!("Volume    {}, {size} MiB, with its data", part.name),
            });
        }
        let wanted = Manifest::parse(copy.manifest.as_bytes())?.volumes;
        if copy.volumes.len() < wanted.len() {
            let text = "WITHOUT   the data of its volumes, it is not in this backup";
            lines.push(text.to_owned());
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
            "Missing   the secrets {}. Please store them first",
            missing.join(", ")
        ));
    }
    for rule in rules(&chosen, &read()?) {
        lines.push(format!("Permitted {}", rule.text));
    }
    for site in &chosen.sheet.sites {
        if chosen.concerns(&site.cubes()) && chosen.pair(site).is_none() {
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
    lines.push(match &wish {
        Wish::Trial(.., target) => format!(
            "Effect    it starts next to the present one, without any connections. The present\n\
             \u{20}         one is not affected. Look at its output, and run commands in it\n\
             End       qf cube stop {target}, then qf cube remove {target}"
        ),
        Wish::Import(..) => "Effect    it starts by itself if it did where it comes from\n\
             Not       permissions and websites. Decide here what it may reach"
            .to_owned(),
        _ => "Effect    Cubes that were supposed to run then are started by themselves".to_owned(),
    });
    Ok(lines.join("\n"))
}

/// Brings everything back. What does not work with a permission is only
/// mentioned: the data is there, and a person can permit it again.
pub(super) fn carry_out(
    words: &[&str],
    passphrase: &[u8],
    progress: &mut Progress,
) -> Result<String, Failure> {
    let wish = Wish::of(words)?;
    let chosen = Chosen::open(&wish, passphrase)?;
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
        let name = chosen.name(copy);
        progress.say(format!("cube {name}"))?;
        let manifest = Manifest::parse(copy.manifest.as_bytes())?;
        let cube = Cube::new(name.clone());
        adopt(
            &cube,
            &manifest,
            &chosen.images,
            &trust,
            copy.wanted || wish.is_trial(),
            || {
                if wish.is_trial() {
                    // Before it runs: it must not disturb anybody for a moment.
                    let reason = "a trial of a backup";
                    confine(&cube, Measure::Separate, "the return of a backup", reason)?;
                }
                for part in &copy.volumes {
                    let place = place(&manifest, &part.name)?;
                    let volume = chosen.volume(copy, part)?.at(place);
                    let what = format!("volume {} of cube {name}", volume.name);
                    bring_back(&volume, &Vault, |file| {
                        let mut step = |bytes| progress.step(bytes, &what);
                        chosen.blocks.bring(&part.map, file, &mut step)
                    })?;
                }
                Ok(())
            },
        )?;
    }
    let names: Vec<&str> = chosen
        .cubes
        .iter()
        .map(|copy| chosen.name(copy).as_str())
        .collect();
    let mut text = if names.is_empty() {
        "nothing was missing".to_owned()
    } else {
        let how = match wish {
            Wish::Trial(..) => "runs without connections",
            Wish::Import(..) => "is here",
            _ => "came back",
        };
        format!("{} {how}", names.join(", "))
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
        let concerns = chosen.concerns(&site.cubes());
        // Without its certificate it has to be published anew.
        if let (true, false, Some(pair)) = (concerns, taken, chosen.pair(site)) {
            rules.push(Rule {
                text: format!("the website {site}"),
                permit: Box::new(move || sites::bring_back(site, pair)),
            });
        }
    }
    rules
}
