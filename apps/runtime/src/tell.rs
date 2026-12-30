//! Puts changed permissions in force everywhere at once.

use std::num::NonZeroU16;

use qf_runtime::{Refreshed, refresh};
use qf_types::{ErrorCode, Failure, Id};

/// What those concerned said about a change.
#[derive(Default)]
pub struct Told {
    /// Connections that had to end.
    ended: usize,
    notes: Vec<String>,
    /// What is permitted but does not work.
    problems: Vec<String>,
    /// The same at the gateway. It names all of its ports.
    ports: Vec<String>,
    /// Who did not answer.
    unconfirmed: Vec<String>,
}

/// Puts a change in force for all of these and waits for them.
pub fn tell(names: &[&Id]) -> Told {
    let mut told = Told::default();
    for name in names {
        match refresh(name) {
            // Both sides count the same connections.
            Ok(Some(Refreshed::InForce {
                ended, problems, ..
            })) => {
                told.ended = told.ended.max(ended);
                if name.is_internet() {
                    told.ports.extend(problems);
                } else {
                    told.problems.extend(problems);
                }
            }
            Ok(Some(Refreshed::AllEnded(reason))) => {
                let note = format!("all connections of {name} were cut off: {reason}");
                told.notes.push(note);
            }
            Ok(Some(Refreshed::Unclear(reason))) => told.unconfirmed.push(reason),
            Ok(None) if name.is_internet() => {
                let note = "the gateway to the internet is not running at the moment";
                told.notes.push(note.to_owned());
            }
            Ok(None) => {}
            Err(failure) => told.unconfirmed.push(failure.to_string()),
        }
    }
    told
}

impl Told {
    /// Adds what others said about the same change.
    pub fn and(mut self, other: Self) -> Self {
        self.ended = self.ended.max(other.ended);
        self.notes.extend(other.notes);
        self.problems.extend(other.problems);
        self.ports.extend(other.ports);
        self.unconfirmed.extend(other.unconfirmed);
        self
    }

    /// The answer after something was permitted that needs these ports of the
    /// server.
    pub fn permitted(mut self, text: &str, ports: &[NonZeroU16]) -> Result<String, Failure> {
        for problem in std::mem::take(&mut self.ports) {
            let own = |port: &NonZeroU16| problem.starts_with(&format!("port {port} "));
            if ports.iter().any(own) {
                self.problems.push(problem);
            } else {
                self.notes.push(problem);
            }
        }
        if self.problems.is_empty() {
            let notes = self.notes.iter().chain(&self.unconfirmed);
            return Ok(format!("{text}{}", lines(notes)));
        }
        let text = format!(
            "{text}\nNOT WORKING YET: {}\nIt is tried again every minute",
            self.problems.join("\n")
        );
        Err(Failure::new(ErrorCode::Unavailable, text))
    }

    /// The answer after something was withdrawn. It is a success only if no
    /// connection is left.
    pub fn withdrawn(&self, text: &str) -> Result<String, Failure> {
        if self.unconfirmed.is_empty() {
            return Ok(format!(
                "{text}\nEnded     {} open connections, none is left{}",
                self.ended,
                lines(self.notes.iter())
            ));
        }
        let text = format!(
            "{text}, new connections are refused.\nNOT CONFIRMED: {}\n\
             Open connections end after 5 minutes at the latest",
            self.unconfirmed.join("\n")
        );
        Err(Failure::new(ErrorCode::UnknownOutcome, text))
    }
}

fn lines<'a>(notes: impl Iterator<Item = &'a String>) -> String {
    notes.map(|note| format!("\nNote      {note}")).collect()
}

/// A note for a Cube that nobody has ever started, perhaps because of a typing
/// mistake in its name.
pub fn unknown_cube(name: &Id) -> Result<String, Failure> {
    let cube = qf_runtime::Cube::new(name.clone());
    Ok(if qf_runtime::revision(&cube)? == "never started" {
        format!("\nNote      no Cube {name} has ever been started here")
    } else {
        String::new()
    })
}
