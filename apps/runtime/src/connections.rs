//! Who may reach whom.

use std::fs;
use std::io::ErrorKind;

use qf_capability::Connection;
use qf_quorum::{Change, change, read};
use qf_runtime::{Cube, internet_log};
use qf_types::{ErrorCode, Failure, Id, OrFail};

use crate::internet;
use crate::tell::{tell, unknown_cube};

/// So many lines of the log are shown.
const LINES: usize = 50;

/// Says what a new permission means.
pub fn preview_allow(rule: &Connection) -> Result<String, Failure> {
    if read()?.connections.contains(rule) {
        let text = format!("{rule} is allowed already");
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    let Connection { from, to, port } = rule;
    let text = format!(
        "Allow     {rule} ({})\n\
         Effect    every run of {from} may open connections to {to} on port {port}.\n\
         \u{20}         They are encrypted between the two Cubes\n\
         Not       connections from {to} to {from}, and other ports{}",
        port.kind(),
        if port.is_udp() {
            "\nNote      UDP knows no connections. Parcels between the same ports count as one,\n\
             \u{20}         until there are none for two minutes"
        } else {
            ""
        }
    );
    Ok(format!(
        "{text}{}{}",
        unknown_cube(from)?,
        unknown_cube(to)?
    ))
}

/// Says what a withdrawal means.
pub fn preview_withdraw(rule: &Connection) -> Result<String, Failure> {
    if !read()?.connections.contains(rule) {
        let text = format!("{rule} is not allowed anyway");
        return Err(Failure::new(ErrorCode::Invalid, text));
    }
    Ok(format!(
        "Withdraw  {rule} ({})\n\
         Effect    {} can no longer reach {} on port {}.\n\
         \u{20}         Open connections are cut off at once, data on its way is lost",
        rule.port.kind(),
        rule.from,
        rule.to,
        rule.port
    ))
}

/// Permits a connection and lets both Cubes know.
pub fn allow(rule: &Connection) -> Result<String, Failure> {
    change(Change::Allow(rule.clone()))?;
    tell(&[&rule.from, &rule.to]).permitted(&format!("{rule} is allowed"), &[])
}

/// Withdraws a permission and makes sure that no connection is left.
pub fn withdraw(rule: &Connection) -> Result<String, Failure> {
    change(Change::Withdraw(rule.clone()))?;
    tell(&[&rule.from, &rule.to]).withdrawn(&format!("{rule} is no longer allowed"))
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
    let state = read()?;
    let mut lines = Vec::new();
    for rule in &state.connections {
        let Connection { from, to, port } = rule;
        if from == name {
            lines.push(format!("may reach {to} on port {port}"));
        } else if to == name {
            lines.push(format!("reachable for {from} on port {port}"));
        }
    }
    lines.extend(internet::about(&state, name));
    if lines.is_empty() {
        lines.push("no connection is allowed".to_owned());
    }
    Ok(format!("Network   {}", lines.join("\n          ")))
}

/// The latest events around the connections of a Cube, or of all of them with
/// the internet.
pub fn log(name: &Id) -> Result<String, Failure> {
    let (file, whose) = if name.is_internet() {
        (
            internet_log(),
            "yet between the Cubes and the internet".to_owned(),
        )
    } else {
        let file = Cube::new(name.clone()).connections_file();
        (file, format!("yet in the latest run of {name}"))
    };
    let text = match fs::read_to_string(file) {
        Err(error) if error.kind() == ErrorKind::NotFound => String::new(),
        text => text.or_fail(ErrorCode::Unavailable, "connection log")?,
    };
    let lines: Vec<&str> = text.lines().collect();
    let latest = &lines[lines.len().saturating_sub(LINES)..];
    Ok(if latest.is_empty() {
        format!("nothing has happened {whose}")
    } else {
        latest.join("\n")
    })
}
