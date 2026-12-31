//! Tells somebody outside of this server when something is wrong, and when that is
//! over.

mod concerns;
mod send;
mod target;

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::Duration;

use qf_service::{DATA, boot, store};
use qf_types::{ErrorCode, Failure, OrFail, date, now};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::unknown;
use concerns::Watch;
use target::Target;

const WHAT: &str = "alerts";
const INTERVAL: Duration = Duration::from_secs(10);
/// What is over sooner than that is not worth a message. In seconds.
const PATIENCE: u64 = 60;
/// Whoever has missed the first message gets another one.
const AGAIN: u64 = 24 * 60 * 60;
/// Longest pause after a message that could not be sent.
const LONGEST: u64 = 30 * 60;

/// Something that is wrong.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Known {
    text: String,
    since: u64,
    /// When somebody was told.
    told: Option<u64>,
    /// Since when it is over.
    over: Option<u64>,
}

/// What this server remembers between two looks and after a restart.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct State {
    /// Identifies the start of the server.
    boot: String,
    /// It was started again, and nobody knows yet.
    restarted: bool,
    known: BTreeMap<String, Known>,
    /// When the latest message was sent.
    sent: Option<u64>,
    /// Why the latest one could not be sent.
    failure: Option<String>,
}

/// Looks and tells, for ever.
pub fn keep() {
    let mut watch = Watch::default();
    let (mut failed, mut pause) = (0_u32, 0_u64);
    loop {
        sleep(INTERVAL);
        let Ok(Some(target)) = target::load() else {
            continue;
        };
        let before = load();
        let mut state = before.clone();
        state.look(watch.look(), now());
        if now() >= pause {
            let sent = state.tell(now(), |text| send::send(&target, text));
            failed = if sent { 0 } else { failed + 1 };
            pause = if sent {
                0
            } else {
                now() + (30 << failed.min(6)).min(LONGEST)
            };
        }
        if state != before {
            let _ = write("state.json", &state);
        }
    }
}

impl State {
    /// Compares with what is wrong now.
    fn look(&mut self, present: BTreeMap<String, String>, now: u64) {
        let boot = boot().unwrap_or_default();
        if self.boot != boot {
            // The first time, nobody was waiting for this server.
            self.restarted = !self.boot.is_empty();
            self.boot = boot;
        }
        for (about, text) in &present {
            let known = self.known.entry(about.clone()).or_insert(Known {
                text: String::new(),
                since: now,
                told: None,
                over: None,
            });
            known.text.clone_from(text);
            known.over = None;
        }
        self.known.retain(|about, known| {
            if !present.contains_key(about) {
                known.over.get_or_insert(now);
            }
            // Nobody needs to hear of something that was over at once.
            known.over.is_none() || known.told.is_some()
        });
    }

    /// Sends what is worth it, if there is anything. Returns whether that worked.
    fn tell(&mut self, now: u64, send: impl Fn(&str) -> Result<(), Failure>) -> bool {
        let mut lines = Vec::new();
        if self.restarted {
            lines.push("The server was started again".to_owned());
        }
        for known in self.known.values() {
            let Known { text, since, .. } = known;
            let elapsed = |then: u64| now.saturating_sub(then);
            match (known.told, known.over) {
                (None, _) if elapsed(*since) >= PATIENCE => lines.push(format!("PROBLEM: {text}")),
                (Some(told), None) if elapsed(told) >= AGAIN => {
                    lines.push(format!("STILL, since {} UTC: {text}", date(*since)));
                }
                (Some(_), Some(over)) if elapsed(over) >= PATIENCE => {
                    lines.push(format!("SOLVED: {text}"));
                }
                _ => {}
            }
        }
        if lines.is_empty() {
            // What could not be told has solved itself.
            self.failure = None;
            return true;
        }
        if let Err(failure) = send(&lines.join("\n")) {
            self.failure = Some(failure.to_string());
            return false;
        }
        self.failure = None;
        self.sent = Some(now);
        self.restarted = false;
        self.known.retain(|_, known| {
            !known
                .over
                .is_some_and(|over| now.saturating_sub(over) >= PATIENCE)
        });
        for known in self.known.values_mut() {
            let due = known
                .told
                .map_or(known.since + PATIENCE, |told| told + AGAIN);
            if known.over.is_none() && now >= due {
                known.told = Some(now);
            }
        }
        true
    }
}

/// Changes with everything that an order depends on.
pub fn revision() -> Result<String, Failure> {
    let target = target::load()?;
    let data = serde_json::to_vec(&target).or_fail(ErrorCode::Invalid, WHAT)?;
    Ok(qf_crypto::digest(&data).to_string())
}

/// Says what an order would do.
pub fn check(words: &[&str], input: &[u8]) -> Result<String, Failure> {
    match words {
        ["alerts-set"] => target::preview(&Target::parse(input)?),
        ["alerts-off"] => Ok(format!(
            "End       messages to {}\n\
             Effect    nobody outside is told any more when something is wrong",
            expect()?.about()
        )),
        ["alerts-test"] => Ok(format!(
            "Send      a message to {} now\n\
             Effect    you see whether it arrives",
            expect()?.about()
        )),
        _ => Err(unknown()),
    }
}

/// Carries an order out.
pub fn run(words: &[&str], input: &[u8]) -> Result<String, Failure> {
    match words {
        ["alerts-set"] => {
            let target = Target::parse(input)?;
            target.store()?;
            // What was wrong before is told anew, to whoever listens now.
            let _ = fs::remove_file(file("state.json"));
            Ok(format!(
                "problems are told to {} from now on. Try it: qf alert test",
                target.about()
            ))
        }
        ["alerts-off"] => {
            expect()?;
            for name in ["target.json", "state.json"] {
                match fs::remove_file(file(name)) {
                    Err(error) if error.kind() == ErrorKind::NotFound => {}
                    done => done.or_fail(ErrorCode::Unavailable, WHAT)?,
                }
            }
            Ok("nobody outside is told any more".to_owned())
        }
        ["alerts-test"] => {
            let target = expect()?;
            send::send(&target, "This is a test. Everything arrives as it should.")?;
            Ok(format!("a message was handed over to {}", target.about()))
        }
        ["alerts"] => list(),
        _ => Err(unknown()),
    }
}

fn expect() -> Result<Target, Failure> {
    target::load()?.ok_or_else(|| {
        let text = "nobody outside is told anything yet: qf alert set <address>";
        Failure::new(ErrorCode::Conflict, text)
    })
}

/// Who is told, and what is wrong at the moment.
fn list() -> Result<String, Failure> {
    let Some(target) = target::load()? else {
        let text = "nobody outside is told when something is wrong. To change that: qf alert set";
        return Ok(text.to_owned());
    };
    let state = load();
    let mut lines = vec![format!("Told      {}", target.about())];
    lines.push(match (&state.failure, state.sent) {
        (Some(failure), _) => format!("WARNING   the latest message could not be sent: {failure}"),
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
    Ok(lines.join("\n"))
}

/// The same as data.
pub fn data() -> Result<Value, Failure> {
    let target = target::load()?;
    let state = load();
    Ok(json!({
        "target": target.map(|target| target.data()),
        "sent": state.sent,
        "failure": state.failure,
    }))
}

/// Something an administrator should know.
pub fn warning() -> Option<String> {
    let failure = load().failure?;
    Some(format!("the latest alert could not be sent: {failure}"))
}

fn load() -> State {
    let data = fs::read(file("state.json")).unwrap_or_default();
    serde_json::from_slice(&data).unwrap_or_default()
}

fn write(name: &str, value: &impl Serialize) -> Result<(), Failure> {
    let data = serde_json::to_vec(value).or_fail(ErrorCode::Invalid, WHAT)?;
    store(&file(name), &data).or_fail(ErrorCode::Unavailable, WHAT)
}

fn file(name: &str) -> PathBuf {
    Path::new(DATA).join("alerts").join(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn wrong(names: &[&str]) -> BTreeMap<String, String> {
        let one = |name: &&str| ((*name).to_owned(), format!("{name} is broken"));
        names.iter().map(one).collect()
    }

    /// One look and the message that follows.
    fn step(state: &mut State, now: u64, names: &[&str]) -> String {
        let told = RefCell::new(String::new());
        state.look(wrong(names), now);
        assert!(state.tell(now, |text| {
            told.borrow_mut().push_str(text);
            Ok(())
        }));
        told.into_inner()
    }

    #[test]
    fn a_problem_is_told_once_and_so_is_its_end() {
        let mut state = State::default();
        assert_eq!(step(&mut state, 1000, &["web"]), "");
        assert_eq!(step(&mut state, 1060, &["web"]), "PROBLEM: web is broken");
        assert_eq!(step(&mut state, 1070, &["web"]), "");
        assert_eq!(step(&mut state, 1080, &[]), "");
        // It was not over for long.
        assert_eq!(step(&mut state, 1090, &["web"]), "");
        assert_eq!(step(&mut state, 1100, &[]), "");
        assert_eq!(step(&mut state, 1160, &[]), "SOLVED: web is broken");
        assert_eq!(step(&mut state, 1170, &[]), "");
    }

    #[test]
    fn what_ends_at_once_is_not_worth_a_message() {
        let mut state = State::default();
        step(&mut state, 1000, &["web"]);
        assert_eq!(step(&mut state, 1050, &[]), "");
        assert_eq!(step(&mut state, 1200, &["web"]), "");
    }

    #[test]
    fn it_is_told_again_after_a_day_and_after_a_failure() {
        let mut state = State::default();
        state.look(wrong(&["web"]), 1000);
        let refuse = |_: &str| Err(Failure::new(ErrorCode::Unavailable, "nobody there"));
        assert!(!state.tell(1060, refuse));
        assert!(state.failure.is_some());
        assert_eq!(step(&mut state, 1090, &["web"]), "PROBLEM: web is broken");
        assert!(state.failure.is_none());
        let later = step(&mut state, 1090 + AGAIN, &["web"]);
        assert!(later.starts_with("STILL, since 1970-01-01"), "{later}");
    }
}
