//! Tells people outside of this server when something is wrong, and when that is
//! over.

mod concerns;
mod rules;
mod send;
mod state;
mod target;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::Duration;

use qf_service::{DATA, store};
use qf_types::{ErrorCode, Failure, OrFail, date, now};
use serde::Serialize;
use serde_json::{Value, json};

use crate::unknown;
use concerns::Watch;
use rules::Rules;
use state::State;
use target::{Target, all};

pub use send::Folder;

const WHAT: &str = "alerts";
const INTERVAL: Duration = Duration::from_secs(10);
/// Longest pause after a message that could not be sent.
const LONGEST: u64 = 30 * 60;

/// Looks and tells, for ever.
pub fn keep() {
    let mut watch = Watch::default();
    // For each receiver how often it failed, and when the next attempt is.
    let mut pauses: BTreeMap<String, (u32, u64)> = BTreeMap::new();
    loop {
        sleep(INTERVAL);
        let (Ok(targets), Ok(rules)) = (all(), Rules::load()) else {
            continue;
        };
        pauses.retain(|name, _| targets.contains_key(name));
        if targets.is_empty() {
            continue;
        }
        let present = watch.look(&rules);
        for (name, target) in targets {
            let before = load(&name);
            let mut state = before.clone();
            let wanted = present.iter().filter(|(about, _)| target.wants(about));
            let wanted = wanted.map(|(about, text)| (about.clone(), text.clone()));
            state.look(wanted.collect(), now());
            state.restarted &= target.wants("restarted");
            let (failed, pause) = pauses.entry(name.clone()).or_default();
            if now() >= *pause {
                let sent = state.tell(now(), &rules, |text| send::send(&target, text));
                *failed = if sent { 0 } else { *failed + 1 };
                *pause = if sent {
                    0
                } else {
                    now() + (30 << (*failed).min(6)).min(LONGEST)
                };
            }
            if state != before {
                let _ = write(&state_of(&name), &state);
            }
        }
    }
}

/// Changes with everything that an order depends on.
pub fn revision() -> Result<String, Failure> {
    let data = serde_json::to_vec(&(all()?, Rules::load()?)).or_fail(ErrorCode::Invalid, WHAT)?;
    Ok(qf_crypto::digest(&data).to_string())
}

/// Says what an order would do.
pub fn check(words: &[&str], input: &[u8]) -> Result<String, Failure> {
    match words {
        ["alerts-set", name] => {
            let (name, target) = Target::parse(name, input)?;
            target::preview(&name, &target)
        }
        ["alerts-off", name] => Ok(format!(
            "End       messages to {}\n\
             Effect    it is not told any more when something is wrong{}",
            expect(name)?.1.about(),
            if all()?.len() == 1 {
                ", and nobody else is"
            } else {
                ""
            }
        )),
        ["alerts-test", name] => Ok(format!(
            "Send      a message to {} now\n\
             Effect    you see whether it arrives",
            expect(name)?.1.about()
        )),
        ["alerts-rules", words @ ..] => Ok(Rules::parse(words)?.describe()),
        _ => Err(unknown()),
    }
}

/// Carries an order out.
pub fn run(words: &[&str], input: &[u8]) -> Result<String, Failure> {
    match words {
        ["alerts-set", name] => {
            let (name, target) = Target::parse(name, input)?;
            target.store(&name)?;
            // What was wrong before is told anew, to whoever listens now.
            let _ = fs::remove_file(file(&state_of(&name)));
            Ok(format!(
                "problems are told to {} from now on. Try it: qf alert test {name}",
                target.about()
            ))
        }
        ["alerts-off", name] => {
            let (name, target) = expect(name)?;
            target::remove(&name)?;
            let _ = fs::remove_file(file(&state_of(&name)));
            Ok(format!("{} is not told any more", target.about()))
        }
        ["alerts-test", name] => {
            let (_, target) = expect(name)?;
            send::send(&target, "This is a test. Everything arrives as it should.")?;
            Ok(format!("a message was handed over to {}", target.about()))
        }
        ["alerts-rules", words @ ..] => {
            Rules::parse(words)?.save()?;
            Ok("problems count from these limits on".to_owned())
        }
        ["alerts"] => list(),
        _ => Err(unknown()),
    }
}

/// The receiver of this name. Without a name, the only one.
fn expect(name: &str) -> Result<(String, Target), Failure> {
    let mut targets = all()?;
    if targets.is_empty() {
        let text = "nobody outside is told anything yet: qf alert set <address>";
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    let names: Vec<&str> = targets.keys().map(String::as_str).collect();
    let text = format!("please name one of these receivers: {}", names.join(", "));
    let found = match name {
        "" if targets.len() == 1 => targets.pop_first(),
        "" => None,
        name => targets.remove_entry(name),
    };
    found.ok_or_else(|| Failure::new(ErrorCode::Invalid, text))
}

/// Who is told, and what is wrong at the moment.
fn list() -> Result<String, Failure> {
    let targets = all()?;
    let mut lines = Vec::new();
    if targets.is_empty() {
        let text = "nobody outside is told when something is wrong. To change that: qf alert set";
        lines.push(text.to_owned());
    }
    for (name, target) in targets {
        let state = load(&name);
        lines.push(format!("Told      {name}: {}", target.about()));
        lines.push(format!("About     {}", target.topics()));
        lines.push(match (&state.failure, state.sent) {
            (Some(failure), _) => {
                format!("WARNING   the latest message could not be sent: {failure}")
            }
            (None, Some(sent)) => format!("Latest    {} UTC", date(sent)),
            (None, None) => "Latest    none was needed yet".to_owned(),
        });
        let present = state.known.values().filter(|known| known.over.is_none());
        lines.extend(present.map(|known| {
            let told = if known.told.is_some() {
                "told"
            } else {
                "not told yet"
            };
            format!("Wrong     {} ({told})", known.text)
        }));
        lines.push(String::new());
    }
    lines.push(Rules::load()?.describe());
    Ok(lines.join("\n"))
}

/// The same as data.
pub fn data() -> Result<Value, Failure> {
    let receivers = all()?.into_iter().map(|(name, target)| {
        let state = load(&name);
        json!({
            "name": name,
            "about": target.about(),
            "mail": target.is_mail(),
            "topics": target.chosen(),
            "sent": state.sent,
            "failure": state.failure,
        })
    });
    Ok(json!({
        "receivers": receivers.collect::<Vec<_>>(),
        "rules": Rules::load()?,
    }))
}

/// Something an administrator should know.
pub fn warning() -> Option<String> {
    let failed = all().ok()?.into_keys().filter_map(|name| {
        let failure = load(&name).failure?;
        Some(format!("the latest alert could not be sent: {failure}"))
    });
    let failed: Vec<String> = failed.collect();
    (!failed.is_empty()).then(|| failed.join("\nWARNING   "))
}

fn load(name: &str) -> State {
    let data = fs::read(file(&state_of(name))).unwrap_or_default();
    serde_json::from_slice(&data).unwrap_or_default()
}

fn write(name: &str, value: &impl Serialize) -> Result<(), Failure> {
    let data = serde_json::to_vec(value).or_fail(ErrorCode::Invalid, WHAT)?;
    store(&file(name), &data).or_fail(ErrorCode::Unavailable, WHAT)
}

fn state_of(name: &str) -> String {
    format!("state-{name}.json")
}

fn file(name: &str) -> PathBuf {
    Path::new(DATA).join("alerts").join(name)
}
