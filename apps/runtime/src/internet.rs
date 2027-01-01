//! What Cubes may reach on the internet, and what is known about both ways.

use qf_capability::{Connection, Exit, Target};
use qf_quorum::{Change, State, change, read};
use qf_runtime::gateway_problem;
use qf_types::{ErrorCode, Failure, Id};

use crate::tell::{tell, unknown_cube};

/// Says what a new permission means.
pub fn preview_allow(exit: &Exit) -> Result<String, Failure> {
    let state = read()?;
    if state.exits.contains(exit) {
        let text = format!("{exit} is allowed already");
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    let Exit { from, to } = exit;
    let shared = if to.goes_by_name() {
        "\nLimit     this goes by the address behind the name. If a provider serves\n\
         \u{20}         other names at the same address, they can be reached as well"
    } else {
        ""
    };
    let kind = kind(to);
    let (place, not) = if to.is_private() {
        let own = if to.is_exact() {
            "connections from there"
        } else {
            "this server itself, and connections from there"
        };
        (
            "which lies in a private network",
            format!("{own} to {from}"),
        )
    } else {
        let text = "private networks, this server itself, and connections from the internet";
        (
            "on the internet",
            format!("{text}\n\u{20}         to {from}"),
        )
    };
    Ok(format!(
        "Allow     {from} to open connections to {to} {place} ({kind})\n\
         Effect    every run of {from} may do that, and may ask for the addresses of names\n\
         Not       {not}\n\
         Yours     what the program sends there, and whether it encrypts it{shared}{}",
        unknown_cube(from)?
    ))
}

/// Says what a withdrawal means.
pub fn preview_withdraw(exit: &Exit) -> Result<String, Failure> {
    let state = read()?;
    if !state.exits.contains(exit) {
        let text = format!("{exit} is not allowed anyway");
        return Err(Failure::new(ErrorCode::Invalid, text));
    }
    let Exit { from, to } = exit;
    let others = state.exits.iter().filter(|other| other.from == *from);
    let others: Vec<String> = others
        .filter(|other| *other != exit)
        .map(|other| other.to.to_string())
        .collect();
    let remains = if others.is_empty() {
        format!("{from} can reach nothing on the internet any more")
    } else {
        format!("{from} may still reach {}", others.join(", "))
    };
    Ok(format!(
        "Withdraw  the way of {from} to {to} on the internet ({})\n\
         Effect    {remains}.\n\
         \u{20}         Open connections that are no longer allowed are cut off at once,\n\
         \u{20}         data on its way is lost",
        kind(to)
    ))
}

fn kind(to: &Target) -> &'static str {
    if to.is_udp() {
        "UDP, no connections over TCP"
    } else {
        "TCP"
    }
}

/// Permits a way out.
pub fn allow(exit: &Exit) -> Result<String, Failure> {
    change(Change::AllowExit(exit.clone()))?;
    // The gateway first, so that it knows the Cube when it comes.
    tell(&[&Id::internet(), &exit.from]).permitted(&format!("{exit} is allowed"), &[])
}

/// Withdraws it and makes sure that no connection is left.
pub fn withdraw(exit: &Exit) -> Result<String, Failure> {
    change(Change::WithdrawExit(exit.clone()))?;
    tell(&[&Id::internet(), &exit.from]).withdrawn(&format!("{exit} is no longer allowed"))
}

/// Lists everything that is permitted between Cubes and the internet.
pub fn list() -> Result<String, Failure> {
    let problem = gateway_problem().map(|problem| format!("\nWARNING: {problem}"));
    Ok(format!("{}{}", permitted()?, problem.unwrap_or_default()))
}

fn permitted() -> Result<String, Failure> {
    let state = read()?;
    let mut lines: Vec<String> = state.exits.iter().map(ToString::to_string).collect();
    lines.extend(state.entries.iter().map(|entry| {
        let introduced = if entry.proxy_protocol {
            ", with the PROXY protocol"
        } else {
            ""
        };
        format!("{entry}{introduced}")
    }));
    lines.extend(state.sites.iter().map(ToString::to_string));
    if lines.is_empty() {
        let text = "no Cube may reach the internet, and none can be reached from there";
        return Ok(text.to_owned());
    }
    Ok(lines.join("\n"))
}

/// Lines about one Cube.
pub fn about(state: &State, name: &Id) -> Vec<String> {
    let mut lines = Vec::new();
    for exit in state.exits.iter().filter(|exit| exit.from == *name) {
        lines.push(format!("may reach {} on the internet", exit.to));
    }
    for entry in state.doors().iter().filter(|entry| entry.cube == *name) {
        lines.push(format!(
            "reachable from the internet, port {} of this server leads to its port {}",
            entry.port, entry.at
        ));
    }
    for site in &state.sites {
        for Connection { from, to, port } in site.inwards() {
            if to == *name {
                lines.push(format!(
                    "shows https://{}, reachable for {from} on port {port}",
                    site.name
                ));
            } else if from == *name {
                lines.push(format!(
                    "may reach {to} on port {port}, for https://{}",
                    site.name
                ));
            }
        }
    }
    lines
}
