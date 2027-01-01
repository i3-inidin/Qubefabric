//! What one receiver knows and still has to be told.

use std::collections::BTreeMap;

use qf_service::boot;
use qf_types::{Failure, date};
use serde::{Deserialize, Serialize};

use super::rules::Rules;

/// Something that is wrong.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Known {
    pub(super) text: String,
    since: u64,
    /// When somebody was told.
    pub(super) told: Option<u64>,
    /// Since when it is over.
    pub(super) over: Option<u64>,
}

/// What this server remembers between two looks and after a restart.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct State {
    /// Identifies the start of the server.
    boot: String,
    /// It was started again, and nobody knows yet.
    pub(super) restarted: bool,
    pub(super) known: BTreeMap<String, Known>,
    /// When the latest message was sent.
    pub(super) sent: Option<u64>,
    /// Why the latest one could not be sent.
    pub(super) failure: Option<String>,
}

impl State {
    /// Compares with what is wrong now.
    pub(super) fn look(&mut self, present: BTreeMap<String, String>, now: u64) {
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
    pub(super) fn tell(
        &mut self,
        now: u64,
        rules: &Rules,
        send: impl Fn(&str) -> Result<(), Failure>,
    ) -> bool {
        let (patience, again) = (rules.patience(), rules.again());
        let mut lines = Vec::new();
        if self.restarted {
            lines.push("The server was started again".to_owned());
        }
        for known in self.known.values() {
            let Known { text, since, .. } = known;
            let elapsed = |then: u64| now.saturating_sub(then);
            match (known.told, known.over) {
                (None, _) if elapsed(*since) >= patience => lines.push(format!("PROBLEM: {text}")),
                (Some(told), None) if elapsed(told) >= again => {
                    lines.push(format!("STILL, since {} UTC: {text}", date(*since)));
                }
                (Some(_), Some(over)) if elapsed(over) >= patience => {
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
                .is_some_and(|over| now.saturating_sub(over) >= patience)
        });
        for known in self.known.values_mut() {
            let due = known
                .told
                .map_or(known.since + patience, |told| told.saturating_add(again));
            if known.over.is_none() && now >= due {
                known.told = Some(now);
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qf_types::ErrorCode;
    use std::cell::RefCell;

    fn wrong(names: &[&str]) -> BTreeMap<String, String> {
        let one = |name: &&str| ((*name).to_owned(), format!("{name} is broken"));
        names.iter().map(one).collect()
    }

    /// One look and the message that follows.
    fn step(state: &mut State, now: u64, names: &[&str]) -> String {
        let told = RefCell::new(String::new());
        state.look(wrong(names), now);
        assert!(state.tell(now, &Rules::default(), |text| {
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
        assert!(!state.tell(1060, &Rules::default(), refuse));
        assert!(state.failure.is_some());
        assert_eq!(step(&mut state, 1090, &["web"]), "PROBLEM: web is broken");
        assert!(state.failure.is_none());
        let later = step(&mut state, 1090 + 24 * 60 * 60, &["web"]);
        assert!(later.starts_with("STILL, since 1970-01-01"), "{later}");
    }
}
