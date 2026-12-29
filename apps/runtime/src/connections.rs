//! Who may reach whom.

use std::fs;
use std::io::ErrorKind;

use qf_capability::Connection;
use qf_quorum::{Change, State, change, read};
use qf_runtime::{Cube, Refreshed, refresh, revision};
use qf_types::{ErrorCode, Failure, Id, OrFail};

/// So many lines of the log are shown.
const LINES: usize = 50;

/// Says what a new permission means.
pub fn preview_allow(rule: &Connection) -> Result<String, Failure> {
    if read()?.connections.contains(rule) {
        let text = format!("{rule} is allowed already");
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    let Connection { from, to, port } = rule;
    let mut text = format!(
        "Allow     {rule} (TCP)\n\
         Effect    every run of {from} may open connections to {to} on port {port}.\n\
         \u{20}         They are encrypted between the two Cubes\n\
         Not       connections from {to} to {from}, and other ports"
    );
    for name in [from, to] {
        let cube = Cube::new(name.clone());
        if revision(&cube)? == "never started" {
            text = format!("{text}\nNote      no Cube {name} has ever been started here");
        }
    }
    Ok(text)
}

/// Says what a withdrawal means.
pub fn preview_withdraw(rule: &Connection) -> Result<String, Failure> {
    if !read()?.connections.contains(rule) {
        let text = format!("{rule} is not allowed anyway");
        return Err(Failure::new(ErrorCode::Invalid, text));
    }
    Ok(format!(
        "Withdraw  {rule} (TCP)\n\
         Effect    {} can no longer reach {} on port {}.\n\
         \u{20}         Open connections are cut off at once, data on its way is lost",
        rule.from, rule.to, rule.port
    ))
}

/// Permits a connection and lets both Cubes know.
pub fn allow(rule: &Connection) -> Result<String, Failure> {
    change(Change::Allow(rule.clone())).map(|_: State| ())?;
    let told = tell(rule);
    let notes = told.notes.iter().chain(&told.unconfirmed);
    let notes: String = notes.map(|note| format!("\nNote      {note}")).collect();
    Ok(format!("{rule} is allowed{notes}"))
}

/// Withdraws a permission and makes sure that no connection is left.
pub fn withdraw(rule: &Connection) -> Result<String, Failure> {
    change(Change::Withdraw(rule.clone())).map(|_: State| ())?;
    let told = tell(rule);
    if told.unconfirmed.is_empty() {
        let notes = told.notes.iter();
        let notes: String = notes.map(|note| format!("\nNote      {note}")).collect();
        return Ok(format!(
            "{rule} is no longer allowed\nEnded     {} open connections, none is left{notes}",
            told.ended
        ));
    }
    let text = format!(
        "{rule} is no longer allowed, new connections are refused.\nNOT CONFIRMED: {}\n\
         Open connections end after 5 minutes at the latest",
        told.unconfirmed.join("\n")
    );
    Err(Failure::new(ErrorCode::UnknownOutcome, text))
}

/// What the two Cubes said about a change.
#[derive(Default)]
struct Told {
    /// Connections that had to end.
    ended: usize,
    notes: Vec<String>,
    /// Who did not answer.
    unconfirmed: Vec<String>,
}

/// Puts a change in force in both Cubes and waits for them.
fn tell(rule: &Connection) -> Told {
    let mut told = Told::default();
    for name in [&rule.from, &rule.to] {
        match refresh(&Cube::new(name.clone())) {
            // Both sides count the same connections.
            Ok(Some(Refreshed::Ended(ended))) => told.ended = told.ended.max(ended),
            Ok(Some(Refreshed::AllEnded(reason))) => {
                let note = format!("all connections of {name} were cut off: {reason}");
                told.notes.push(note);
            }
            Ok(None) => {}
            Err(failure) => told.unconfirmed.push(failure.to_string()),
        }
    }
    told
}

/// Lists all permissions.
pub fn list() -> Result<String, Failure> {
    let rules = read()?.connections;
    if rules.is_empty() {
        return Ok("no connection is allowed, every Cube is on its own".to_owned());
    }
    let lines: Vec<String> = rules.iter().map(ToString::to_string).collect();
    Ok(lines.join("\n"))
}

/// What one Cube may reach and by whom it can be reached.
pub fn about(name: &Id) -> Result<String, Failure> {
    let rules = read()?.connections;
    let mut lines = Vec::new();
    for rule in &rules {
        let Connection { from, to, port } = rule;
        if from == name {
            lines.push(format!("may reach {to} on port {port}"));
        } else if to == name {
            lines.push(format!("reachable for {from} on port {port}"));
        }
    }
    if lines.is_empty() {
        lines.push("no connection is allowed".to_owned());
    }
    Ok(format!("Network   {}", lines.join("\n          ")))
}

/// The latest events around the connections of a Cube.
pub fn log(cube: &Cube) -> Result<String, Failure> {
    let text = match fs::read_to_string(cube.connections_file()) {
        Err(error) if error.kind() == ErrorKind::NotFound => String::new(),
        text => text.or_fail(ErrorCode::Unavailable, "connection log")?,
    };
    let lines: Vec<&str> = text.lines().collect();
    let latest = &lines[lines.len().saturating_sub(LINES)..];
    Ok(if latest.is_empty() {
        format!(
            "nothing has happened yet in the latest run of {}",
            cube.name()
        )
    } else {
        latest.join("\n")
    })
}
