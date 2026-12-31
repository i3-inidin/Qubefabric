//! Updates of Cubes, restarts of the server, and the maintenance window.

use std::path::Path;

use qf_quorum::read;
use qf_runtime::{
    Manifest, Target, Window, cancel, clear_window, describe_updates, force, job_revision,
    manifest, order_back, order_restart, order_update, pending, preview_back, preview_cancel,
    preview_force, preview_prolong, preview_restart, preview_update, preview_window, prolong,
    renew, revision, set_window, window,
};
use qf_types::{ErrorCode, Failure};
use serde_json::{Value, json};

use crate::keys::trust;
use crate::kms::{Vault, needed};
use crate::{cube, input, secrets, sites, unknown};

/// Names the state an order depends on.
pub fn base(words: &[&str]) -> Result<String, Failure> {
    match words {
        ["cube-update" | "cube-back", name, ..] => {
            let state = read()?;
            let cube = cube(name)?;
            Ok(format!(
                "{}/{}/{} {} {}",
                state.host,
                state.epoch,
                state.revision,
                revision(&cube)?,
                job_revision(&Target::Cube(cube.name().clone()))?
            ))
        }
        ["server-restart"] => job_revision(&Target::Server),
        ["update-cancel" | "update-continue", whom] => job_revision(&target(whom)?),
        ["window-set", ..] | ["window-clear"] => {
            Ok(window()?.map_or_else(|| "no window".to_owned(), |window| window.to_string()))
        }
        _ => Err(unknown()),
    }
}

/// Says what an order would do.
pub fn check(words: &[&str]) -> Result<String, Failure> {
    match words {
        ["cube-update", name, images] => {
            let manifest = Manifest::parse(&input()?)?;
            if !manifest.volumes.is_empty() {
                needed()?;
            }
            secrets::needed(&manifest)?;
            preview_update(&cube(name)?, &manifest, Path::new(images), &trust()?)
        }
        ["cube-back", name] => preview_back(&cube(name)?, &trust()?),
        ["server-restart"] => preview_restart(),
        ["update-cancel", whom] => preview_cancel(&target(whom)?),
        ["update-continue", whom] => preview_prolong(&target(whom)?),
        ["window-set", times, end] => preview_window(Some(&parse(times, end)?)),
        ["window-clear"] => preview_window(None),
        _ => Err(unknown()),
    }
}

/// Says what it means not to wait. The first line names what was seen, and comes
/// back with the decision.
pub fn check_force(whom: &str) -> Result<String, Failure> {
    let (seen, text) = preview_force(&target(whom)?)?;
    Ok(format!("{seen}\n{text}"))
}

/// Carries an order out.
pub fn run(words: &[&str]) -> Result<String, Failure> {
    match words {
        ["cube-update", name, images] => {
            let manifest = Manifest::parse(&input()?)?;
            order_update(&cube(name)?, &manifest, Path::new(images), &trust()?)
        }
        ["cube-back", name] => order_back(&cube(name)?, &trust()?),
        ["renew", name] => {
            let cube = cube(name)?;
            sites::prepare(cube.name())?;
            renew(&cube, &trust()?, &Vault)
        }
        ["manifest", name] => manifest(&cube(name)?),
        ["server-restart"] => order_restart(),
        ["update-force", whom] => force(&target(whom)?, &input()?),
        ["update-cancel", whom] => cancel(&target(whom)?),
        ["update-continue", whom] => prolong(&target(whom)?),
        ["updates"] => describe_updates(),
        ["window-set", times, end] => {
            let window = parse(times, end)?;
            set_window(&window)?;
            Ok(format!("updates begin between {window} from now on"))
        }
        ["window-clear"] => {
            clear_window()?;
            Ok("updates begin at once from now on".to_owned())
        }
        _ => Err(unknown()),
    }
}

/// Lines for the state of the server.
pub fn about() -> Result<Vec<String>, Failure> {
    let lines = pending()?.into_iter().map(|update| {
        let mark = if update.urgent {
            "WARNING   nobody new is let in for a long time:"
        } else {
            "Update   "
        };
        let text = update.text.replace('\n', "\n          ");
        format!("{mark} {}: {text}", update.target)
    });
    Ok(lines.collect())
}

/// The same as data.
pub fn data() -> Result<[Value; 2], Failure> {
    let updates = pending()?.into_iter().map(|update| {
        let cube = match &update.target {
            Target::Cube(cube) => Some(cube.as_str()),
            Target::Server => None,
        };
        json!({
            "cube": cube,
            "detail": update.text,
            "begun": update.begun,
            "urgent": update.urgent,
        })
    });
    let window = window()?.map(|window| json!({ "times": window.to_string(), "ask": window.ask }));
    Ok([updates.collect(), json!(window)])
}

fn target(whom: &str) -> Result<Target, Failure> {
    if whom == "--server" {
        return Ok(Target::Server);
    }
    Ok(Target::Cube(cube(whom)?.name().clone()))
}

fn parse(times: &str, end: &str) -> Result<Window, Failure> {
    let ask = match end {
        "ask" => true,
        "continue" => false,
        _ => return Err(Failure::new(ErrorCode::Invalid, "end of the window")),
    };
    Window::parse(times, ask)
}
