//! How long logs are kept, and who else gets them.
//!
//! What was sent is remembered with a number for the audit and a place in the file
//! for each Cube. Nothing is sent twice unless an answer got lost, and nothing is
//! left out as long as the other side can be reached often enough.

mod collect;
mod shape;
mod target;

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::Duration;

use qf_audit::{Entry, Journal, Step, Writer, expire};
use qf_service::DATA;
use qf_types::{ErrorCode, Failure, OrFail, date, now};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::care::{load, save};
use crate::unknown;
use collect::{Batch, Places};
use target::Target;

const INTERVAL: Duration = Duration::from_secs(10);
/// Longest pause after something could not be sent. In seconds.
const LONGEST: u64 = 5 * 60;
const DAY: u64 = 24 * 60 * 60;
/// So long nobody is alarmed.
const PATIENCE: u64 = 15 * 60;

/// For how many days entries of the audit are kept.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Keeping {
    /// Nothing means for ever.
    days: Option<u64>,
}

/// How it goes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct State {
    sent: Option<u64>,
    /// Since when it does not work, and why.
    since: Option<u64>,
    failure: Option<String>,
}

impl Keeping {
    fn load() -> Result<Self, Failure> {
        Ok(load(&file("keeping.json"))?.unwrap_or_default())
    }

    fn parse(text: &str) -> Result<Self, Failure> {
        if text == "forever" {
            return Ok(Self::default());
        }
        let days = text.parse().ok().filter(|days| (1..=36_500).contains(days));
        let refuse = || {
            let text = "please give a number of days from 1 to 36500, or: forever";
            Failure::new(ErrorCode::Invalid, text)
        };
        days.map(|days| Self { days: Some(days) })
            .ok_or_else(refuse)
    }

    fn describe(self) -> String {
        self.days
            .map_or_else(|| "for ever".to_owned(), |days| format!("for {days} days"))
    }
}

/// Changes with everything that an order depends on.
pub fn base() -> Result<String, Failure> {
    let all = serde_json::to_vec(&(Keeping::load()?, target::load()?));
    let all = all.or_fail(ErrorCode::Invalid, "logs")?;
    Ok(qf_crypto::digest(&all).to_string())
}

/// Says what an order would do.
pub fn check(words: &[&str], input: &[u8]) -> Result<String, Failure> {
    match words {
        ["log-keep", days] => {
            let keeping = Keeping::parse(days)?;
            let effect = if keeping.days.is_none() {
                "no entry is removed any more"
            } else {
                "older entries are removed every day, and nobody can bring them back.\n\
                 \u{20}         The rest can still be checked for changes. What has to be sent \
                 somewhere\n\
                 \u{20}         else stays until that is done"
            };
            Ok(format!(
                "Keep      entries of the audit {}\n\
                 Before    {}\n\
                 Effect    {effect}",
                keeping.describe(),
                Keeping::load()?.describe()
            ))
        }
        ["log-forward"] => target::preview(&Target::parse(input)?),
        ["log-forward-off"] => Ok(format!(
            "End       sending logs to {}\n\
             Effect    what is there already stays there",
            expect()?.about()
        )),
        ["log-forward-test"] => Ok(format!(
            "Send      one entry to {} now\n\
             Effect    you see whether it is accepted",
            expect()?.about()
        )),
        _ => Err(unknown()),
    }
}

/// Carries an order out.
pub fn run(words: &[&str], input: &[u8]) -> Result<String, Failure> {
    match words {
        ["log-keep", days] => {
            let keeping = Keeping::parse(days)?;
            save(&file("keeping.json"), &keeping)?;
            Ok(format!(
                "entries of the audit are kept {}",
                keeping.describe()
            ))
        }
        ["log-forward"] => {
            let target = Target::parse(input)?;
            // A new receiver gets everything that is still there.
            let same = target::load()?.is_some_and(|before| before.about() == target.about());
            target.store()?;
            if !same {
                forget("places.json")?;
            }
            forget("state.json")?;
            Ok(format!(
                "logs are sent to {} from now on. Try it: qf log test",
                target.about()
            ))
        }
        ["log-forward-off"] => {
            expect()?;
            for name in ["target.json", "places.json", "state.json"] {
                forget(name)?;
            }
            Ok("logs are not sent anywhere any more".to_owned())
        }
        ["log-forward-test"] => {
            let target = expect()?;
            target.send(&Batch::test())?;
            Ok(format!("{} has accepted an entry", target.about()))
        }
        _ => Err(unknown()),
    }
}

fn expect() -> Result<Target, Failure> {
    target::load()?.ok_or_else(|| {
        let text = "logs are not sent anywhere: qf log forward <address>";
        Failure::new(ErrorCode::Conflict, text)
    })
}

fn forget(name: &str) -> Result<(), Failure> {
    match fs::remove_file(file(name)) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        done => done.or_fail(ErrorCode::Unavailable, "logs"),
    }
}

/// Sends and removes, for ever.
pub fn keep() {
    let (mut failed, mut pause, mut looked) = (0_u32, 0_u64, 0_u64);
    loop {
        sleep(INTERVAL);
        if now() >= pause
            && let Ok(Some(target)) = target::load()
        {
            let mut state = State::load();
            let before = state.clone();
            match forward(&target) {
                Ok(0) => {
                    failed = 0;
                    state.solved();
                }
                Ok(_) => {
                    failed = 0;
                    state.solved();
                    state.sent = Some(now());
                }
                Err(failure) => {
                    failed += 1;
                    pause = now() + (10 << failed.min(6)).min(LONGEST);
                    state.since.get_or_insert(now());
                    state.failure = Some(failure.to_string());
                }
            }
            // Somebody may have ended it meanwhile.
            if state != before && matches!(target::load(), Ok(Some(_))) {
                let _ = save(&file("state.json"), &state);
            }
        }
        if looked / DAY != now() / DAY {
            looked = now();
            clean_up();
        }
    }
}

impl State {
    fn load() -> Self {
        load(&file("state.json")).ok().flatten().unwrap_or_default()
    }

    fn solved(&mut self) {
        (self.since, self.failure) = (None, None);
    }
}

/// Sends what is new, in parts. Returns how many lines that were.
fn forward(target: &Target) -> Result<usize, Failure> {
    let mut count = 0;
    loop {
        let mut places = Places::load()?;
        let batch = collect::next(target, &mut places)?;
        if batch.is_empty() {
            // Files that were replaced are noted nevertheless.
            places.save()?;
            return Ok(count);
        }
        target.send(&batch)?;
        places.save()?;
        count += batch.len();
    }
}

/// Removes entries of the audit that are too old.
fn clean_up() {
    let Ok(Keeping { days: Some(days) }) = Keeping::load() else {
        return;
    };
    // What still has to be sent stays.
    let up_to = match target::load() {
        Ok(Some(target)) if target.audit => match Places::load() {
            Ok(places) => Some(places.audit),
            Err(_) => return,
        },
        Ok(_) => None,
        Err(_) => return,
    };
    let result = expire(now().saturating_sub(days * DAY), up_to);
    let (step, detail) = match result {
        Ok(0) => return,
        Ok(count) => (
            Step::Done,
            format!("{count} entries older than {days} days"),
        ),
        Err(failure) => (Step::Failed, failure.to_string()),
    };
    let _ = Writer.record(Entry {
        actor: "server".to_owned(),
        action: "remove-old-entries".to_owned(),
        target: "logs".to_owned(),
        order: String::new(),
        step,
        detail,
    });
}

/// What somebody should hear of.
pub fn concern() -> Option<String> {
    let target = target::load().ok()??;
    let state = State::load();
    let since = state
        .since
        .filter(|since| now().saturating_sub(*since) >= PATIENCE)?;
    Some(format!(
        "Logs could not be sent to {} since {} UTC: {}",
        target.about(),
        date(since),
        state.failure.unwrap_or_default()
    ))
}

/// For people.
pub fn describe() -> Vec<String> {
    let mut lines = Vec::new();
    if let Ok(keeping) = Keeping::load() {
        lines.push(format!("Kept      the audit {}", keeping.describe()));
    }
    if let Ok(Some(target)) = target::load() {
        let state = State::load();
        let latest = match (state.failure, state.sent) {
            (Some(failure), _) => format!("which fails: {failure}"),
            (None, Some(sent)) => format!("last on {} UTC", date(sent)),
            (None, None) => "nothing yet".to_owned(),
        };
        lines.push(format!("Sent      logs to {}, {latest}", target.about()));
    }
    lines
}

/// The same as data.
pub fn data() -> Result<Value, Failure> {
    let state = State::load();
    Ok(json!({
        "days": Keeping::load()?.days,
        "target": target::load()?.map(|target| target.data()),
        "sent": state.sent,
        "failure": state.failure,
    }))
}

fn file(name: &str) -> PathBuf {
    Path::new(DATA).join("forward").join(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_to_keep_makes_sense() {
        assert_eq!(Keeping::parse("400").unwrap().days, Some(400));
        assert_eq!(Keeping::parse("forever").unwrap().days, None);
        for text in ["0", "-1", "36501", "a year", ""] {
            assert!(Keeping::parse(text).is_err(), "{text}");
        }
    }
}
