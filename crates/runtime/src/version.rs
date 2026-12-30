//! Which programs of Qubefabric itself belong to an earlier version.
//!
//! An update of Qubefabric does not touch running Cubes. The programs around
//! them continue from the folder of the version that has started them.

use std::fs;
use std::path::PathBuf;

use qf_types::{ErrorCode, Failure, Id, OrFail};

use crate::door::callers;
use crate::gateway::{gateway_process, kill_gateway};

/// Names everything that still runs with an earlier version.
///
/// # Errors
///
/// Fails if the processes of the server cannot be listed.
pub fn outdated() -> Result<Vec<String>, Failure> {
    let what = "cannot look at the processes of this server";
    let mut names = Vec::new();
    for entry in fs::read_dir("/proc").or_fail(ErrorCode::Unavailable, what)? {
        let folder = entry.or_fail(ErrorCode::Unavailable, what)?.path();
        // A process may end while one looks at it.
        let Ok(words) = fs::read(folder.join("cmdline")) else {
            continue;
        };
        let mut words = words.split(|&byte| byte == 0);
        let supervisor = words.next().is_some_and(is_runtime) && words.next() == Some(b"supervise");
        let name = words.next().map(String::from_utf8_lossy);
        if let Some(name) = name.filter(|_| supervisor)
            && is_foreign(folder.join("exe"))
        {
            names.push(format!("cube {name}"));
        }
    }
    if has_outdated_gateway() {
        names.push("the gateway to the internet".to_owned());
    }
    names.sort();
    Ok(names)
}

/// Lets the present version take over the gateway as soon as nobody uses it.
pub(crate) fn renew_gateway() {
    if !has_outdated_gateway() {
        return;
    }
    if callers(&Id::internet()).is_ok_and(|callers| callers.is_empty()) {
        // The next one waits already and clears up behind it. If it does not
        // work, the next attempt follows.
        let _ = kill_gateway();
    }
}

fn has_outdated_gateway() -> bool {
    gateway_process().is_some_and(|number| is_foreign(format!("/proc/{number}/exe").into()))
}

fn is_runtime(path: &[u8]) -> bool {
    path.rsplit(|&byte| byte == b'/').next() == Some(b"qf-runtime")
}

/// Whether a program lies in another folder than this one.
fn is_foreign(link: PathBuf) -> bool {
    let (Ok(program), Ok(own)) = (fs::read_link(link), std::env::current_exe()) else {
        return false;
    };
    program.parent() != own.parent()
}
