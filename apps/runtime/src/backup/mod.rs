//! Backups of this server: when they are made, and what is known about them.

mod plan;
mod restore;
mod work;

use std::path::Path;

use qf_audit::location;
use qf_backup::{Name, Place};
use qf_types::{ErrorCode, Failure, OrFail, date, now};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::job::Job;
use crate::unknown;

pub use plan::keep;
pub use work::work;

/// Making a backup and bringing one back exclude each other.
const JOB: Job = Job {
    name: "backup",
    what: "a backup or its return",
};
/// Without a newer one, somebody should know. In seconds.
const OLD: u64 = 2 * 24 * 60 * 60;

/// How far the present or latest work is.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct State {
    /// Whether a backup is brought back. Otherwise one is made.
    returns: bool,
    /// What exactly, for people.
    about: String,
    started: u64,
    ended: Option<u64>,
    /// What is done, for people.
    detail: String,
    failure: Option<String>,
}

/// Changes with everything that an order depends on.
pub fn base(words: &[&str]) -> Result<String, Failure> {
    match words {
        ["backup-set", ..] | ["backup-off"] => Ok(plan::load()?.map_or_else(
            || "no plan".to_owned(),
            |plan| format!("{} {} {}", plan.folder.display(), plan.time, plan.kept),
        )),
        ["backup-now"] => Ok("backup".to_owned()),
        ["backup-cancel"] => Ok(JOB
            .read::<State>()
            .map_or_else(|| "none".to_owned(), |state| state.started.to_string())),
        ["restore", _, cube @ ..] => restore::revision(cube.first().copied()),
        _ => Err(unknown()),
    }
}

/// Says what an order would do.
pub fn check(words: &[&str]) -> Result<String, Failure> {
    match words {
        ["backup-set", folder, time, kept] => plan::preview(folder, time, kept),
        ["backup-off"] => plan::preview_off(),
        ["backup-now"] => plan::preview_now(),
        ["backup-cancel"] => {
            JOB.expect_running()?;
            let about = JOB
                .read()
                .map_or_else(String::new, |state: State| state.about);
            Ok(format!(
                "End       {about}\n\
                 Effect    earlier backups stay as they are. What is half done is not used"
            ))
        }
        ["restore", name] => restore::preview(&Name::parse(name)?, None),
        ["restore", name, cube] => restore::preview(&Name::parse(name)?, Some(cube)),
        _ => Err(unknown()),
    }
}

/// Carries an order out.
pub fn run(words: &[&str]) -> Result<String, Failure> {
    match words {
        ["backup-set", folder, time, kept] => plan::set(folder, time, kept),
        ["backup-off"] => plan::off(),
        ["backup-now"] => {
            plan::expect()?;
            JOB.begin(&["backup-work"], &[])?;
            Ok("a backup is being made".to_owned())
        }
        ["backup-cancel"] => {
            JOB.cancel()?;
            Ok("it is being ended".to_owned())
        }
        ["restore", name] => restore::begin(&["restore-work", name]),
        ["restore", name, cube] => restore::begin(&["restore-work", name, cube]),
        ["backups"] => list(),
        ["backups", "data"] => data().map(|data| data.to_string()),
        _ => Err(unknown()),
    }
}

/// Lists all backups in the folder for people.
fn list() -> Result<String, Failure> {
    let Some(plan) = plan::load()? else {
        return Ok("no backups are made. To change that: qf backup set <folder>".to_owned());
    };
    let mut lines = vec![format!(
        "Folder    {}\nMade      every day at {}, the latest {} are kept",
        plan.folder.display(),
        plan.time,
        plan.kept
    )];
    lines.extend(about(JOB.read(), JOB.is_running()));
    lines.extend(warning()?.map(|text| format!("WARNING   {text}")));
    for (name, about) in Place::new(&plan.folder).list()? {
        let private = if about.private {
            ""
        } else {
            ", without secrets"
        };
        lines.push(format!(
            "{name}\n  From    {}, {}\n  Cubes   {}\n  Volumes {} MiB{private}",
            about.host,
            date(name.begun()),
            about.cubes.join(", "),
            about.filled_mib
        ));
    }
    Ok(lines.join("\n"))
}

fn about(state: Option<State>, running: bool) -> Option<String> {
    let state = state?;
    let end = match (&state.failure, state.ended) {
        _ if running => format!("under way: {}", state.detail),
        (Some(failure), _) => format!("failed: {failure}"),
        (None, Some(ended)) => format!("done on {}. {}", date(ended), state.detail),
        (None, None) => "interrupted".to_owned(),
    };
    Some(format!("Latest    {}\n          {end}", state.about))
}

/// The same as data, together with the list.
fn data() -> Result<Value, Failure> {
    let Some(plan) = plan::load()? else {
        return Ok(json!({ "all": [], "problem": null }));
    };
    Ok(match Place::new(&plan.folder).list() {
        Err(failure) => json!({ "all": [], "problem": failure.to_string() }),
        Ok(all) => {
            let all = all.into_iter().map(|(name, about)| {
                let mut data = json!(about);
                data["name"] = name.to_string().into();
                data["begun"] = name.begun().into();
                data
            });
            json!({ "all": all.collect::<Vec<_>>(), "problem": null })
        }
    })
}

/// Everything but the list. It never waits for the other disk.
pub fn overview() -> Result<Value, Failure> {
    let running = JOB.is_running();
    let mut latest = json!(JOB.read::<State>());
    if !latest.is_null() {
        latest["running"] = running.into();
    }
    Ok(json!({
        "plan": plan::load()?,
        "latest": latest,
        "warning": warning()?,
        "keys": crate::kms::current()?.is_some(),
    }))
}

/// Something an administrator should know.
pub fn warning() -> Result<Option<String>, Failure> {
    let Some(plan) = plan::load()? else {
        return Ok(None);
    };
    if JOB.is_running() {
        return Ok(None);
    }
    let last = plan::last();
    if let Some(failure) = last.failure {
        return Ok(Some(format!("the latest backup failed: {failure}")));
    }
    let latest = last.succeeded.unwrap_or(plan.since);
    if now().saturating_sub(latest) > OLD {
        let text = format!("there is no backup since {}", date(latest));
        return Ok(Some(text));
    }
    Ok(None)
}

/// Fails if the folder is of no use.
fn suitable(folder: &str) -> Result<(), Failure> {
    let path = Path::new(folder);
    let real = path.canonicalize();
    let real = real.or_fail(ErrorCode::Invalid, &format!("there is no folder {folder}"))?;
    if !path.is_absolute() || real != path || !real.is_dir() {
        let text = format!("{folder} is not the full path of a folder");
        return Err(Failure::new(ErrorCode::Invalid, text));
    }
    if path.starts_with(qf_service::DATA) || path.starts_with(location()?) {
        let text = "this folder belongs to Qubefabric itself, please choose another one";
        return Err(Failure::new(ErrorCode::Invalid, text));
    }
    Ok(())
}
