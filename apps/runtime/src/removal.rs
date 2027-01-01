//! Deletes a Cube together with everything that only concerns it.

use qf_quorum::{State, read};
use qf_runtime::{Cube, removable, remove};
use qf_types::{ErrorCode, Failure, Id};
use qf_volume::{Volume, delete};

use crate::{backup, care, connections, internet, manner, ports, sites, volumes};

/// Changes with everything that would be lost.
pub fn revision(cube: &Cube) -> Result<String, Failure> {
    let volumes = Volume::of(cube.name())?;
    let volumes: Vec<&str> = volumes.iter().map(Volume::id).collect();
    Ok(format!(
        "{} {}",
        qf_runtime::revision(cube)?,
        volumes.join(" ")
    ))
}

/// Says what would be lost.
pub fn preview(cube: &Cube) -> Result<String, Failure> {
    removable(cube)?;
    let name = cube.name();
    let mut text = format!(
        "Delete    cube {name}\n\
         Lost      its settings, its output and the way back to its former version"
    );
    for volume in Volume::of(name)? {
        text.push_str(&format!(
            "\nLost      volume {}, {} MiB, with all its data. Nobody can bring it back",
            volume.name,
            volume.size_mib()
        ));
    }
    for rule in rules(&read()?, name) {
        text.push_str(&format!("\nWithdrawn {rule}"));
    }
    Ok(text)
}

/// Deletes it. If something goes wrong on the way, the order can be repeated.
pub fn carry_out(cube: &Cube) -> Result<String, Failure> {
    removable(cube)?;
    let name = cube.name();
    let state = read()?;
    let concerns = |other: &Id| other == name;
    for site in state.sites.iter().filter(|site| concerns(&site.cube)) {
        finished(sites::remove(&site.name))?;
    }
    for site in manner::without(&state, name) {
        finished(manner::shape(&site))?;
    }
    for entry in state.entries.iter().filter(|entry| concerns(&entry.cube)) {
        finished(ports::close(entry.port))?;
    }
    for exit in state.exits.iter().filter(|exit| concerns(&exit.from)) {
        finished(internet::withdraw(exit))?;
    }
    for rule in &state.connections {
        if concerns(&rule.from) || concerns(&rule.to) {
            finished(connections::withdraw(rule))?;
        }
    }
    for volume in Volume::of(name)? {
        volumes::unused(&volume)?;
        delete(&volume)?;
    }
    remove(cube)?;
    care::forget(name);
    backup::forget(name);
    Ok(format!("cube {name} was deleted"))
}

/// The Cube does not run, so nothing can use a withdrawn permission. If somebody
/// else did not answer, they learn of it with their next regular renewal.
fn finished(result: Result<String, Failure>) -> Result<(), Failure> {
    match result {
        Err(failure) if failure.code() != ErrorCode::UnknownOutcome => Err(failure),
        _ => Ok(()),
    }
}

fn rules(state: &State, name: &Id) -> Vec<String> {
    let mut rules = Vec::new();
    let sites = state.sites.iter().filter(|site| site.cube == *name);
    rules.extend(sites.map(|site| format!("the website https://{}", site.name)));
    for site in manner::without(state, name) {
        rules.push(format!("its paths of the website https://{}", site.name));
    }
    let entries = state.entries.iter().filter(|entry| entry.cube == *name);
    rules.extend(entries.map(|entry| format!("port {} of this server", entry.port)));
    let exits = state.exits.iter().filter(|exit| exit.from == *name);
    rules.extend(exits.map(|exit| format!("its way to {} on the internet", exit.to)));
    let connections = state.connections.iter();
    let connections = connections.filter(|rule| rule.from == *name || rule.to == *name);
    rules.extend(connections.map(|rule| format!("the connection {rule}")));
    rules
}
