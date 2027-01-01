//! `qf-images`, the program that fetches an image and looks at what is in it.
//!
//! Nothing that comes from elsewhere is trusted here, so it has no rights: it is
//! started with a user number of its own and can only write to one folder. What
//! it finds is checked again before anybody relies on it.

mod documents;
mod look;
mod registry;

use std::fs;
use std::io::{Read, Write, stderr, stdin};
use std::path::Path;
use std::process::ExitCode;

use qf_supply::{Reference, Weaknesses, inspect};
use qf_types::{ErrorCode, Failure, OrFail};
use registry::Registry;
use rustix::process::{
    DumpableBehavior, Signal, geteuid, set_dumpable_behavior, set_parent_process_death_signal,
};
use rustix::thread::set_no_new_privs;
use serde::Deserialize;
use serde::de::DeserializeOwned;

/// Largest order. It can name all packages of an image.
const INPUT_LIMIT: u64 = 16 * 1024 * 1024;

/// What to fetch. It comes from the helper with root rights.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Order {
    /// Name of the image.
    reference: String,
    /// Who asks, if the registry wants to know: name and password.
    account: Option<(String, String)>,
    /// Do not ask for known weaknesses.
    offline: bool,
}

fn main() -> ExitCode {
    let folder = std::env::args_os().nth(1).unwrap_or_default();
    let folder = Path::new(&folder);
    let result = match std::env::args().nth(2).as_deref() {
        None => prepare().and_then(|order| work(&order, folder)),
        Some("look") => prepare().and_then(|order| look::look(&order, folder)),
        Some(_) => Err(Failure::new(ErrorCode::Invalid, "please use qf")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            let _ = writeln!(stderr(), "{failure}");
            ExitCode::FAILURE
        }
    }
}

/// Gives up everything that could be misused and reads the order.
fn prepare<T: DeserializeOwned>() -> Result<T, Failure> {
    let what = "cannot prepare the work";
    if geteuid().is_root() {
        let text = "this program does not work with root rights";
        return Err(Failure::new(ErrorCode::Denied, text));
    }
    set_parent_process_death_signal(Some(Signal::KILL)).or_fail(ErrorCode::Unavailable, what)?;
    set_no_new_privs(true).or_fail(ErrorCode::Unavailable, what)?;
    set_dumpable_behavior(DumpableBehavior::NotDumpable).or_fail(ErrorCode::Unavailable, what)?;
    let mut data = Vec::new();
    let read = stdin().take(INPUT_LIMIT).read_to_end(&mut data);
    read.or_fail(ErrorCode::Invalid, what)?;
    serde_json::from_slice(&data).or_fail(ErrorCode::Invalid, what)
}

/// Fetches the image into a folder and describes it in the file `found.json`.
fn work(order: &Order, folder: &Path) -> Result<(), Failure> {
    let reference = Reference::parse(&order.reference)?;
    Registry::new(&reference, order.account.clone(), folder).fetch()?;
    documents::progress(folder, "looking at its content");
    let image = inspect(folder)?;
    let weaknesses = if order.offline {
        let reason = "nobody was to be asked".to_owned();
        Weaknesses::NotChecked { reason }
    } else {
        qf_weakness::look_up(image.contents()).unwrap_or_else(|failure| {
            // Not knowing them is no reason to do without the image.
            let reason: String = failure.to_string().chars().take(200).collect();
            Weaknesses::NotChecked {
                reason: reason.replace(char::is_control, " "),
            }
        })
    };
    let found = image.found(&reference.to_string(), weaknesses)?;
    let what = "cannot describe the image";
    let data = serde_json::to_vec(&found).or_fail(ErrorCode::Invalid, what)?;
    fs::write(folder.join("found.json"), data).or_fail(ErrorCode::Unavailable, what)
}
