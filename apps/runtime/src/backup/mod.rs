//! Backups of this server: when they are made, and what is known about them.

mod export;
mod plan;
mod restore;
mod scope;
mod source;
mod work;

use qf_backup::Place;
use qf_types::{Failure, date, now};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::job::Job;
use crate::{input, root, unknown};

pub use plan::{folder, go_to, is_time, keep, today_at};
pub use scope::{forget, of as scope};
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
    /// What exactly, for people.
    about: String,
    started: u64,
    ended: Option<u64>,
    /// What is done, for people.
    detail: String,
    failure: Option<String>,
}

/// Whether this is about backups and other copies.
pub fn knows(words: &[&str]) -> bool {
    let first = words.first().copied().unwrap_or_default();
    first.starts_with("backup-")
        || [
            "backups",
            "restore",
            "cube-export",
            "cube-import",
            "export-delete",
        ]
        .contains(&first)
}

/// Changes with everything that an order depends on.
pub fn base(words: &[&str]) -> Result<String, Failure> {
    match words {
        ["backup-set", ..] | ["backup-off"] => {
            let present = plan::load()?.map_or_else(
                || "no plan".to_owned(),
                |plan| {
                    let (folder, kept) = (plan.folder.display(), plan.describe_kept());
                    format!("{folder} {} {kept}", plan.time)
                },
            );
            Ok(format!("{} {present}", root::revision()?))
        }
        ["backup-now"] => Ok("backup".to_owned()),
        ["backup-cancel"] => Ok(JOB
            .read::<State>()
            .map_or_else(|| "none".to_owned(), |state| state.started.to_string())),
        ["backup-scope", cube, _] => scope::revision(cube),
        ["cube-export", cube] => qf_runtime::revision(&crate::cube(cube)?),
        ["export-delete", name] => Ok(export::open(name)?.2.ended.to_string()),
        ["restore" | "backup-try" | "cube-import", ..] => {
            restore::revision(source::Wish::of(words)?.target())
        }
        _ => Err(unknown()),
    }
}

/// Says what an order would do.
pub fn check(words: &[&str]) -> Result<String, Failure> {
    match words {
        ["backup-set", folder, rest @ ..] => plan::preview(folder, four(rest)?),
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
        ["backup-scope", cube, scope] => scope::preview(cube, scope),
        ["cube-export", cube] => export::preview(cube, &input()?),
        ["export-delete", name] => export::preview_delete(name),
        ["restore" | "backup-try", ..] => restore::preview(words, &[]),
        ["cube-import", ..] => restore::preview(words, &input()?),
        _ => Err(unknown()),
    }
}

/// Carries an order out.
pub fn run(words: &[&str]) -> Result<String, Failure> {
    match words {
        ["backup-set", folder, rest @ ..] => plan::set(folder, four(rest)?),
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
        ["backup-scope", cube, scope] => scope::set(cube, scope),
        ["cube-export", cube] => {
            JOB.begin(&["export-work", cube], &input()?)?;
            Ok(format!("cube {cube} is being exported"))
        }
        ["export-delete", name] => export::delete(name),
        ["restore" | "backup-try", ..] => restore::begin(words, &[]),
        ["cube-import", ..] => restore::begin(words, &input()?),
        ["backups"] => list(),
        ["backups", "data"] => data().map(|data| data.to_string()),
        _ => Err(unknown()),
    }
}

/// The times of day, and how many of the latest, of weeks and of months are kept.
fn four<'a>(words: &[&'a str]) -> Result<[&'a str; 4], Failure> {
    words.try_into().map_err(|_| unknown())
}

/// Lists all exports and backups in their folders for people.
fn list() -> Result<String, Failure> {
    let plan = plan::load()?;
    let mut lines = vec![plan.as_ref().map_or_else(
        || "no backups are made. To change that: qf backup set <name>".to_owned(),
        |plan| {
            format!(
                "Folder    {}\nMade      every day at {}\nKept      {}",
                plan.folder.display(),
                plan.describe_times(),
                plan.describe_kept()
            )
        },
    )];
    lines.extend(about(JOB.read(), JOB.is_running()));
    for (name, about) in export::list()? {
        let (cubes, when) = (about.cubes.join(", "), date(about.ended));
        lines.push(format!(
            "Export    {name}, cube {cubes} from {}, {when}",
            about.host
        ));
    }
    let Some(plan) = plan else {
        return Ok(lines.join("\n"));
    };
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
    let exports = export::data()?;
    let Some(plan) = plan::load()? else {
        return Ok(json!({ "all": [], "problem": null, "exports": exports }));
    };
    Ok(match Place::new(&plan.folder).list() {
        Err(failure) => {
            json!({ "all": [], "problem": failure.to_string(), "exports": exports })
        }
        Ok(all) => {
            let all = all.into_iter().map(|(name, about)| {
                let mut data = json!(about);
                data["name"] = name.to_string().into();
                data["begun"] = name.begun().into();
                data
            });
            json!({ "all": all.collect::<Vec<_>>(), "problem": null, "exports": exports })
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
