//! The process that makes a backup or brings one back.

use std::collections::BTreeMap;
use std::fs::File;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::{Duration, Instant};

use qf_audit::{Entry, Journal, Step, Writer};
use qf_backup::{
    About, Blocks, CubeCopy, Holder, Kept, Map, Name, Place, Private, Seal, Sheet, VolumeCopy,
};
use qf_quorum::read;
use qf_runtime::{Cube, Manifest, copy_image, manifest};
use qf_supply::{Trust, sweep};
use qf_types::{Digest, ErrorCode, Failure, Id, OrFail, now};
use qf_volume::{Keys, Still, Volume};
use rustix::fs::statvfs;

use super::plan::{self, Last};
use super::scope::Scope;
use super::source::Wish;
use super::{JOB, State, export, restore, scope};
use crate::keys::trust;
use crate::kms::{Vault, current};
use crate::{secrets, sites, usage};

pub(super) const MIB: u64 = 1024 * 1024;
/// The other disk never gets completely full.
const KEPT_FREE: u64 = 1024 * MIB;
/// A volume that never stands still for long enough is given up.
const ATTEMPTS: u32 = 5;

/// Follows the work, tells others about it and ends it if they want that.
pub(super) struct Progress {
    state: State,
    /// Bytes.
    done: u64,
    told: Instant,
}

impl Progress {
    fn new(state: State) -> Self {
        Self {
            state,
            done: 0,
            told: Instant::now(),
        }
    }

    /// Says what comes next.
    pub(super) fn say(&mut self, detail: String) -> Result<(), Failure> {
        JOB.go_on()?;
        self.state.detail = detail;
        self.done = 0;
        JOB.note(&self.state)
    }

    /// So many bytes were dealt with.
    pub(super) fn step(&mut self, bytes: u64, what: &str) -> Result<(), Failure> {
        self.done += bytes;
        if self.told.elapsed() < Duration::from_secs(1) {
            return Ok(());
        }
        self.told = Instant::now();
        JOB.go_on()?;
        self.state.detail = format!("{what}, {} MiB", self.done / MIB);
        JOB.note(&self.state)
    }
}

/// Does the work these words name, and notes how it went.
pub fn work(words: &[&str]) -> Result<(), Failure> {
    let _lock = JOB.enter()?;
    let (action, about) = match words {
        ["return-work", rest @ ..] => {
            let action = match rest[0] {
                "backup-try" => "try-backup",
                "cube-import" => "import-cube",
                _ => "restore",
            };
            (action, Wish::of(rest)?.describe())
        }
        ["export-work", cube] => ("export-cube", format!("the export of cube {cube}")),
        _ => ("back-up", "a backup of this server".to_owned()),
    };
    let makes = action == "back-up";
    let passphrase = if makes { Vec::new() } else { crate::input()? };
    let state = State {
        about,
        started: now(),
        ended: None,
        detail: "beginning".to_owned(),
        failure: None,
    };
    JOB.note(&state)?;
    JOB.started()?;
    let mut last = plan::last();
    if makes {
        last.begun = state.started;
        // An interruption counts as a failure.
        last.failure = Some("it was interrupted".to_owned());
        plan::note(&last)?;
    }
    let mut progress = Progress::new(state);
    let result = match words {
        ["return-work", rest @ ..] => restore::carry_out(rest, &passphrase, &mut progress),
        ["export-work", cube] => export::carry_out(cube, &passphrase, &mut progress),
        _ => back_up(&mut progress),
    };
    let mut state = progress.state;
    state.ended = Some(now());
    match &result {
        Ok(text) => state.detail.clone_from(text),
        Err(failure) => state.failure = Some(failure.to_string()),
    }
    if makes {
        last = Last {
            begun: last.begun,
            succeeded: if result.is_ok() {
                Some(last.begun)
            } else {
                last.succeeded
            },
            // A person knows what they have ended.
            failure: state.failure.clone().filter(|_| !JOB.is_cancelled()),
        };
        // Only if there still is a plan.
        if plan::load()?.is_some() {
            plan::note(&last)?;
        }
    }
    record(action, &state);
    JOB.note(&state)
}

fn record(action: &str, state: &State) {
    let (step, detail) = match &state.failure {
        None => (Step::Done, state.detail.clone()),
        Some(failure) => (Step::Failed, failure.clone()),
    };
    // The work itself is done, with or without this entry.
    let _ = Writer.record(Entry {
        actor: "server".to_owned(),
        action: action.to_owned(),
        target: state.about.clone(),
        order: String::new(),
        step,
        detail,
    });
}

/// What the wrapped key of a backup is for.
pub(super) fn purpose(name: &Name) -> String {
    format!("qubefabric backup {name}")
}

fn back_up(progress: &mut Progress) -> Result<String, Failure> {
    let plan = plan::expect()?;
    let place = Place::new(&plan.folder);
    place.check()?;
    let state = read()?;
    let server = Id::parse(&state.host).or_fail(ErrorCode::UnknownOutcome, "name of the server")?;
    let name = Name::new(server.clone(), now());
    let trust = trust()?;
    let mut hints = Vec::new();
    let mut cubes = Vec::new();
    for cube in Cube::all()? {
        // Without a manifest it was never started.
        let Ok(text) = manifest(&cube) else {
            continue;
        };
        let scope = scope::of(cube.name())?;
        if scope == Scope::Nothing {
            continue;
        }
        progress.say(format!("cube {}", cube.name()))?;
        let blocks = place.blocks(&name);
        let copy = CubeCopy {
            name: cube.name().clone(),
            volumes: match scope {
                Scope::Everything => volumes(cube.name(), &plan.folder, &blocks, progress)?,
                _ => Vec::new(),
            },
            wanted: cube.is_wanted(),
            manifest: text,
        };
        hints.extend(image(&copy, &trust, &place.images(&name)));
        cubes.push(copy);
    }
    let volumes = cubes.iter().flat_map(|cube| &cube.volumes);
    let filled = volumes.map(|volume| volume.map.filled()).sum::<u64>();
    let has_kms = current()?.is_some();
    let about = About {
        host: usage::host(),
        ended: now(),
        cubes: cubes.iter().map(|cube| cube.name.to_string()).collect(),
        filled_mib: filled.div_ceil(MIB),
        private: has_kms,
    };
    let private = if has_kms {
        Private {
            secrets: secrets::all()?,
            certificates: sites::pairs(&state),
            volumes: BTreeMap::new(),
        }
    } else {
        Private::default()
    };
    let sheet = Sheet {
        cubes,
        connections: state.connections,
        exits: state.exits,
        entries: state.entries,
        sites: state.sites,
        image_keys: state.image_keys,
    };
    progress.say("the settings".to_owned())?;
    let seal = |key: &[u8]| Vault.wrap(key, &purpose(&name)).map(Holder::Kms);
    let content = has_kms.then_some((&private, &seal as &Seal<'_>));
    place.store(&name, &about, &sheet, content)?;
    progress.say("removing what is not needed any more".to_owned())?;
    tidy(&place, &name, &server, plan.kept())?;
    let count = about.cubes.len();
    let mut text = format!("{count} Cubes, {} MiB in their volumes", about.filled_mib);
    for hint in hints {
        text.push_str(&format!(". {hint}"));
    }
    Ok(text)
}

/// The image of a Cube. Without it the Cube can only come back if somebody still
/// has it, which is better than no backup.
fn image(copy: &CubeCopy, trust: &Trust, to: &Path) -> Option<String> {
    let manifest = Manifest::parse(copy.manifest.as_bytes());
    let copied = manifest.and_then(|manifest| copy_image(&manifest, trust, to));
    let failure = copied.err()?;
    Some(format!(
        "The image of {} is missing in it: {failure}",
        copy.name
    ))
}

/// All volumes of a Cube as they were at one and the same moment.
pub(super) fn volumes(
    cube: &Id,
    folder: &Path,
    blocks: &Blocks,
    progress: &mut Progress,
) -> Result<Vec<VolumeCopy>, Failure> {
    let volumes = Volume::of(cube)?;
    if volumes.is_empty() {
        return Ok(Vec::new());
    }
    let mut copy = |volume: &Volume| -> Result<Map, Failure> {
        let what = format!("volume {} of cube {cube}", volume.name);
        blocks.keep(&volume.data()?, &mut |bytes| {
            has_room(folder)?;
            progress.step(bytes, &what)
        })
    };
    if volumes.iter().any(Volume::is_open) {
        // Most of it is stored now. Later, while programs have to wait, only what
        // has changed since then takes time to write.
        for volume in &volumes {
            copy(volume)?;
        }
    }
    for _ in 0..ATTEMPTS {
        let before = stamps(&volumes)?;
        let still = Still::new(&volumes)?;
        let maps: Vec<Map> = volumes.iter().map(&mut copy).collect::<Result<_, _>>()?;
        if !still.end() || stamps(&volumes)? != before {
            continue;
        }
        return volumes
            .iter()
            .zip(maps)
            .map(|(volume, map)| {
                Ok(VolumeCopy {
                    name: volume.name.clone(),
                    about: volume.about()?,
                    map,
                })
            })
            .collect();
    }
    let text = format!("cube {cube} was started and stopped all the time");
    Err(Failure::new(ErrorCode::Conflict, text))
}

/// Changes if a volume was opened or closed in the meantime.
fn stamps(volumes: &[Volume]) -> Result<Vec<(bool, Option<i64>)>, Failure> {
    let stamp = |file: File| file.metadata().map(|data| data.mtime()).ok();
    volumes
        .iter()
        .map(|volume| {
            let open = volume.is_open();
            // While it is open, the file keeps changing until it stands still.
            Ok((open, if open { None } else { stamp(volume.data()?) }))
        })
        .collect()
}

fn has_room(folder: &Path) -> Result<(), Failure> {
    let disk = statvfs(folder).or_fail(ErrorCode::Unavailable, "cannot look at the other disk")?;
    if disk.f_bavail.saturating_mul(disk.f_frsize) < KEPT_FREE {
        let text = "the disk for the backups has less than 1 GiB left";
        return Err(Failure::new(ErrorCode::Exhausted, text));
    }
    Ok(())
}

fn tidy(place: &Place, name: &Name, server: &Id, kept: Kept) -> Result<(), Failure> {
    let sheets = place.tidy(server, kept)?;
    let cubes = sheets.iter().flat_map(|sheet| &sheet.cubes);
    let images: Vec<Digest> = cubes
        .map(|cube| Manifest::parse(cube.manifest.as_bytes()).map(|manifest| manifest.image))
        .collect::<Result<_, _>>()?;
    if place.images(name).exists() {
        sweep(&place.images(name), &images)?;
    }
    Ok(())
}
