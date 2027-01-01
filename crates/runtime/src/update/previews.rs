//! Says what an order about updates would do, without doing it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use qf_flow::Caller;
use qf_supply::Trust;
use qf_types::{ErrorCode, Failure, Id};
use serde::{Deserialize, Serialize};

use super::job::{Job, Phase, Target, expect, load};
use super::orders::is_restarting;
use super::restart::running;
use super::window::{Window, window};
use crate::cube::{Cube, STOCK};
use crate::door::{callers, describe};
use crate::manifest::Manifest;
use crate::preview::contents;
use crate::quarantine::refuse_isolated;
use crate::record::Record;
use crate::start::check_server;
use crate::status::{Observed, observe, unclear};
use crate::wanted;

/// Everything a person sees before they decide not to wait. It travels with the
/// decision, so that it never covers more than that.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Seen {
    /// Name of the job.
    pub(super) job: String,
    /// Connections that hold it up, by the Cube they lead to.
    pub(super) open: BTreeMap<Id, Vec<u64>>,
    /// Cubes that were asked to stop and still run.
    pub(super) stuck: BTreeSet<Id>,
}

impl Seen {
    pub(super) fn now(job: &Job) -> Result<Self, Failure> {
        look(job).map(|(seen, _)| seen)
    }

    /// Whether a decision about `shown` covers all of this. Whoever has left in
    /// the meantime does not matter.
    pub(super) fn is_part_of(&self, shown: &Self) -> bool {
        self.open.iter().all(|(cube, numbers)| {
            let shown = shown.open.get(cube).map_or(&[][..], Vec::as_slice);
            numbers.iter().all(|number| shown.contains(number))
        })
    }
}

/// What holds a job up, and the same in words.
fn look(job: &Job) -> Result<(Seen, String), Failure> {
    let running = running()?;
    let cubes: Vec<&Id> = match &job.target {
        Target::Cube(cube) => vec![cube],
        Target::Server => running.keys().collect(),
    };
    let mut seen = Seen {
        job: job.name.clone(),
        open: BTreeMap::new(),
        stuck: BTreeSet::new(),
    };
    let mut text = String::new();
    for cube in cubes {
        let mut callers: Vec<Caller> = callers(cube)?;
        if job.target == Target::Server {
            // Other Cubes stop before the one they need.
            callers.retain(|caller| caller.from.is_internet());
        }
        if !callers.is_empty() {
            text.push_str(&format!("\nCut off   {} to {cube}", describe(&callers)));
            let numbers = callers.into_iter().flat_map(|caller| caller.numbers);
            seen.open.insert(cube.clone(), numbers.collect());
        }
        let asked = match &job.target {
            Target::Cube(_) => matches!(job.phase, Phase::Stopping(_)),
            Target::Server => job.stopped.contains(cube),
        };
        if asked && running.contains_key(cube) {
            text.push_str(&format!(
                "\nEnd       the program of cube {cube}, which was asked to stop and still runs.\n\
                 \u{20}         What it has not stored is lost"
            ));
            seen.stuck.insert(cube.clone());
        }
    }
    Ok((seen, text))
}

/// Names the job an order is about.
///
/// # Errors
///
/// Fails if it cannot be read.
pub fn revision(target: &Target) -> Result<String, Failure> {
    Ok(load(target)?.map_or_else(|| "no update".to_owned(), |job| job.name))
}

/// Fails if this Cube cannot be updated at the moment.
pub(super) fn check_update(cube: &Cube) -> Result<(), Failure> {
    check_server()?;
    refuse_isolated(cube)?;
    let name = cube.name();
    let observed = Record::load(cube)?.map(|record| observe(cube, &record));
    let runs = match observed.transpose()? {
        Some(Observed::Remains) => return Err(unclear(cube)),
        Some(Observed::Recorded(_) | Observed::Gone) | None => false,
        Some(_) => true,
    };
    if !runs && !cube.is_wanted() {
        let text = format!(
            "cube {name} is not running. Simply start it with its new manifest: qf cube start"
        );
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    if load(&Target::Cube(name.clone()))?.is_some() {
        let text = format!(
            "an update of cube {name} is under way already. To break it off: qf update cancel {name}"
        );
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    if is_restarting()? {
        let text = "the server is about to restart, please try again after that";
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    Ok(())
}

/// Describes an update.
///
/// # Errors
///
/// Fails if it could not succeed, for example because of a missing signature.
pub fn preview_update(
    cube: &Cube,
    manifest: &Manifest,
    images: &Path,
    trust: &Trust,
) -> Result<String, Failure> {
    check_update(cube)?;
    let approval = trust.approve(images, &manifest.image)?;
    let name = cube.name();
    if wanted::is_latest(cube, &manifest.source) {
        return Ok(format!(
            "Restart   cube {name}\n{}\n\
             Begins    {}\n\
             Effect    1. Nobody new is let in. Who is connected may finish.\n\
             \u{20}         2. Its program is asked to stop.\n\
             \u{20}         3. It starts again as before and lets everybody in",
            contents(cube, manifest, &approval)?,
            beginning()?,
        ));
    }
    let former = match Record::load(cube)? {
        Some(record) if record.image == approval.digest().to_string() => {
            "\nBefore    the same image".to_owned()
        }
        Some(record) => format!("\nBefore    {}", record.image),
        None => String::new(),
    };
    Ok(format!(
        "Update    cube {name}\n{}{former}\n\
         Begins    {}\n\
         Effect    1. Nobody new is let in. Who is connected may finish.\n\
         \u{20}         2. Its program is asked to stop.\n\
         \u{20}         3. The new version starts and lets everybody in.\n\
         \u{20}         If it cannot start, the former version starts again",
        contents(cube, manifest, &approval)?,
        beginning()?,
    ))
}

/// Describes the way back to the former version.
///
/// # Errors
///
/// The same, and if there is none.
pub fn preview_back(cube: &Cube, trust: &Trust) -> Result<String, Failure> {
    preview_update(cube, &wanted::former(cube)?, Path::new(STOCK), trust)
}

/// Describes a restart of the server.
///
/// # Errors
///
/// Fails if it was ordered already.
pub fn preview_restart() -> Result<String, Failure> {
    if load(&Target::Server)?.is_some() {
        let text = "a restart is under way already. To break it off: qf update cancel --server";
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    let running = running()?;
    let names = |names: Vec<&str>| {
        if names.is_empty() {
            "none".to_owned()
        } else {
            names.join(", ")
        }
    };
    let (again, over): (Vec<_>, Vec<_>) = running
        .keys()
        .partition(|name| Cube::new((*name).clone()).is_wanted());
    let words = |list: Vec<&Id>| names(list.into_iter().map(Id::as_str).collect());
    let lost = if over.is_empty() {
        String::new()
    } else {
        format!(
            "\nLost      {}: they do not start again by themselves",
            words(over)
        )
    };
    Ok(format!(
        "Restart   this server\n\
         Cubes     {}{lost}\n\
         Begins    {}\n\
         Effect    1. One Cube after the other lets nobody new in, callers before those they\n\
         \u{20}            call. Who is connected may finish. Then its program is asked to stop.\n\
         \u{20}         2. The server restarts.\n\
         \u{20}         3. All Cubes start again. Those with volumes need the KMS for that",
        words(again),
        beginning()?,
    ))
}

fn beginning() -> Result<String, Failure> {
    Ok(match window()? {
        None => "at once".to_owned(),
        Some(window) => format!("in the maintenance window {window}"),
    })
}

/// Describes not to wait any longer. The first line names what was seen.
///
/// # Errors
///
/// Fails if there is no such update.
pub fn preview_force(target: &Target) -> Result<(String, String), Failure> {
    let job = expect(target)?;
    let (seen, mut text) = look(&job)?;
    if text.is_empty() {
        text.push_str("\nCut off   nobody, nobody is connected at the moment");
    }
    let begins = if job.phase == Phase::Waiting {
        "\nBegins    now, without waiting for the maintenance window"
    } else {
        ""
    };
    let base = serde_json::to_string(&seen);
    let base = base.map_err(|_| Failure::new(ErrorCode::Invalid, "cannot describe it"))?;
    let text = format!(
        "Force     the update of {target}{begins}{text}\n\
         After it  programs that were not asked yet are asked to stop, with their usual time.\n\
         \u{20}         Whoever connects from now on is not cut off without asking you again"
    );
    Ok((base, text))
}

/// Describes breaking an update off.
///
/// # Errors
///
/// Fails if there is no such update.
pub fn preview_cancel(target: &Target) -> Result<String, Failure> {
    let job = expect(target)?;
    let staying = staying(&job).map(|text| format!("\nNote      {text}"));
    let stopped = match (&job.phase, target) {
        (Phase::Waiting, _) => "\nEffect    it has not begun, nothing changes",
        (Phase::Stopping(_), Target::Cube(_)) => {
            "\nEffect    its program was asked to stop already. Then the former version starts again"
        }
        (_, Target::Cube(_)) => "\nEffect    everybody is let in again",
        (_, Target::Server) => {
            "\nEffect    everybody is let in again, and Cubes that were stopped for it start again"
        }
    };
    Ok(format!(
        "Cancel    the update of {target}{stopped}{}",
        staying.unwrap_or_default()
    ))
}

/// Names the Cubes that were stopped for a job and do not start again by
/// themselves.
pub(super) fn staying(job: &Job) -> Option<String> {
    let stopped: Vec<&Id> = match &job.target {
        Target::Cube(cube) if matches!(job.phase, Phase::Stopping(_)) => vec![cube],
        Target::Cube(_) => Vec::new(),
        Target::Server => job.stopped.iter().collect(),
    };
    let staying = stopped
        .into_iter()
        .filter(|cube| !Cube::new((*cube).clone()).is_wanted());
    let names: Vec<&str> = staying.map(Id::as_str).collect();
    (!names.is_empty()).then(|| {
        let names = names.join(", ");
        format!("as their manifests say, these do not start again by themselves: {names}")
    })
}

/// Describes letting an update continue.
///
/// # Errors
///
/// Fails if there is no such update.
pub fn preview_prolong(target: &Target) -> Result<String, Failure> {
    expect(target)?;
    Ok(format!(
        "Continue  the update of {target}, also after the end of the maintenance window"
    ))
}

/// Describes a new maintenance window, or none.
///
/// # Errors
///
/// Fails if the present one cannot be read.
pub fn preview_window(new: Option<&Window>) -> Result<String, Failure> {
    let before = window()?.map_or_else(|| "none".to_owned(), |window| window.to_string());
    let after = match new {
        None => "none, updates begin at once".to_owned(),
        Some(window) if window.ask => format!(
            "{window} every day, by the clock of this server\n\
             Its end   updates that still wait for somebody ask a person"
        ),
        Some(window) => format!(
            "{window} every day, by the clock of this server\n\
             Its end   what has begun continues until it is finished"
        ),
    };
    Ok(format!("Window    {after}\nBefore    {before}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_decision_covers_those_who_were_shown_and_nobody_else() {
        let seen = |numbers: &[u64]| Seen {
            job: "job".to_owned(),
            open: BTreeMap::from([(Id::parse("db").unwrap(), numbers.to_vec())]),
            stuck: BTreeSet::new(),
        };
        let shown = seen(&[4, 5]);
        for (now, covered) in [
            (&[4, 5][..], true),
            (&[5], true),
            (&[], true),
            (&[5, 6], false),
        ] {
            assert_eq!(seen(now).is_part_of(&shown), covered, "{now:?}");
        }
        let mut other = seen(&[4]);
        other.open.insert(Id::parse("web").unwrap(), vec![4]);
        assert!(!other.is_part_of(&shown));
    }
}
