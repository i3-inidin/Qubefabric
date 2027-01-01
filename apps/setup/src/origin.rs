//! Remembers where the source code of Qubefabric lies.

use std::fs;
use std::path::Path;

use qf_service::{DATA, store};
use qf_types::{ErrorCode, Failure, OrFail};
use serde_json::json;

use crate::place::is_installed;
use crate::{say, system};

/// `qf-runtime` builds newer versions from there.
pub fn remember(folder: &Path, branch: &str) -> Result<(), Failure> {
    system::as_root()?;
    let refuse = |text: &str| Err(Failure::new(ErrorCode::Invalid, text));
    if !is_installed() {
        return refuse("Qubefabric is not installed here");
    }
    if !folder.is_absolute() || !folder.join("source/.git").is_dir() {
        return refuse("there is no source code in this folder");
    }
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"-_./".contains(&byte);
    if branch.is_empty() || branch.starts_with('-') || !branch.bytes().all(plain) {
        return refuse("this is no name of a branch");
    }
    let what = "cannot remember the source code";
    let place = Path::new(DATA).join("system");
    let data = json!({ "folder": folder, "branch": branch }).to_string();
    fs::create_dir_all(&place)
        .and_then(|()| store(&place.join("origin.json"), data.as_bytes()))
        .or_fail(ErrorCode::Unavailable, what)?;
    say("Qubefabric can be updated in its web interface from now on");
    Ok(())
}
