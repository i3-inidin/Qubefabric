//! Fetches certificates for websites and for the web interface, and renews them in
//! time, without a person.
//!
//! The authority asks for a proof under the name, on port 80. The Cube `ingress`
//! shows it. As long as there is no website, this program does.

mod authority;
mod dialog;
mod door;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::Duration;

use qf_audit::{Entry, Journal, Step, Writer};
use qf_crypto::Certificate;
use qf_service::{RUN, store};
use qf_types::{ErrorCode, Failure, OrFail, now};
use serde::{Deserialize, Serialize};

use crate::envoy::Shown;
use crate::proof::{Proof, load};
use crate::{address, sites};

pub use authority::{describe, preview, revision, set};

const INTERVAL: Duration = Duration::from_secs(5);
const HOUR: u64 = 60 * 60;

/// How the attempts for one website went.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Attempts {
    failed: u32,
    reason: String,
    /// Not before this time, in seconds since 1970.
    next: u64,
}

type All = BTreeMap<String, Attempts>;

/// Looks now and then whether a certificate is needed. Never ends.
pub fn keep() {
    // What was shown belonged to an attempt that nobody continues.
    let _ = fs::remove_file(proofs());
    loop {
        sleep(INTERVAL);
        // If the state cannot be read, others say so.
        let Ok(state) = qf_quorum::read() else {
            continue;
        };
        // After a start of the server, its certificate is not in memory yet. If
        // that fails, the next round tries again.
        let _ = address::hand_over(&state);
        for name in sites::names(&state) {
            if is_due(name) {
                attempt(name, !state.sites.is_empty());
            }
        }
    }
}

/// Whether the certificate for this name is to be fetched now.
fn is_due(name: &str) -> bool {
    let Ok(stored) = load(name) else {
        return false;
    };
    let waits = attempts().get(name).is_some_and(|one| one.next > now());
    if !stored.automatic || waits {
        return false;
    }
    let certificate = Certificate::from_pem(stored.certificate.as_bytes());
    // None at all, or one that nobody can read, is replaced as well.
    certificate.and_then(|one| one.is_ending()).unwrap_or(true)
}

/// Once there are websites, port 80 belongs to the Cube `ingress`.
fn attempt(name: &str, ingress: bool) {
    if ingress && !sites::is_receiving() {
        // Nothing was asked, so the next look can follow at once.
        let reason = "the Cube ingress is not running. It has to show the authority a proof";
        let failed = attempts().get(name).map_or(0, |one| one.failed);
        let waiting = Attempts {
            failed,
            reason: reason.to_owned(),
            next: 0,
        };
        remember(name, Some(waiting));
        return;
    }
    let result = fetch(name, ingress);
    let (step, detail) = match &result {
        Ok(()) => (Step::Done, String::new()),
        Err(failure) => (Step::Failed, failure.to_string()),
    };
    let after = result.err().map(|failure| {
        let failed = attempts().get(name).map_or(0, |one| one.failed) + 1;
        Attempts {
            failed,
            reason: failure.to_string(),
            // Authorities turn away whoever asks too often: 1, 2, 4, 8, 16 hours.
            next: now() + (HOUR << (failed - 1).min(4)),
        }
    });
    remember(name, after);
    // The website works either way. That it is not recorded is noticed elsewhere.
    let _ = Writer.record(Entry {
        actor: "server".to_owned(),
        action: "fetch-certificate".to_owned(),
        target: format!("website {name}"),
        order: String::new(),
        step,
        detail,
    });
}

fn fetch(name: &str, ingress: bool) -> Result<(), Failure> {
    let (key, request) = qf_crypto::request(name)?;
    let certificate = dialog::ask(name, &request, ingress);
    if ingress {
        // Nobody has to see it any more.
        show(None)?;
    }
    let proof = Proof {
        certificate: certificate?,
        key,
        automatic: true,
    };
    proof.check(name)?;
    sites::renew(name, &proof)
}

/// What went wrong for a website, and when the next attempt follows.
pub fn trouble(name: &str) -> Option<String> {
    let one = attempts().remove(name)?;
    let minutes = one.next.saturating_sub(now()).div_ceil(60);
    let next = match minutes {
        0 => return Some(one.reason),
        1..=90 => format!("in {minutes} minutes"),
        _ => format!("in {} hours", minutes.div_ceil(60)),
    };
    Some(format!("{}. The next attempt follows {next}", one.reason))
}

/// Forgets what went wrong, so that the next attempt follows at once.
pub fn forget(name: &str) {
    remember(name, None);
}

fn attempts() -> All {
    let data = fs::read(place("certificates.json")).unwrap_or_default();
    serde_json::from_slice(&data).unwrap_or_default()
}

fn remember(name: &str, one: Option<Attempts>) {
    let before = attempts();
    let mut all = before.clone();
    match one {
        Some(one) => all.insert(name.to_owned(), one),
        None => all.remove(name),
    };
    if all != before
        && let Ok(data) = serde_json::to_vec(&all)
    {
        let _ = store(&place("certificates.json"), &data);
    }
}

/// What the Cube `ingress` has to show an authority right now.
pub fn shown() -> Vec<Shown> {
    let data = fs::read(proofs()).unwrap_or_default();
    serde_json::from_slice(&data).unwrap_or_default()
}

/// Lets it show this, or nothing.
fn show(one: Option<Shown>) -> Result<(), Failure> {
    let what = "cannot show the proof for a certificate";
    let list: Vec<Shown> = one.into_iter().collect();
    let data = serde_json::to_vec(&list).or_fail(ErrorCode::Invalid, what)?;
    store(&proofs(), &data).or_fail(ErrorCode::Unavailable, what)?;
    sites::publish()
}

fn proofs() -> PathBuf {
    place("certificate-proofs.json")
}

fn place(name: &str) -> PathBuf {
    Path::new(RUN).join(name)
}
