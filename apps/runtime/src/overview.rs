//! The whole server at a glance, as data for the web interface.
//!
//! It never waits for anything outside of this server. Whether the KMS can be
//! reached is therefore a question of its own.

use qf_quorum::{State as Confirmed, read};
use qf_runtime::{Cube, Report, Room, STOCK, State, halted, has_command, has_support, status};
use qf_storage::{Purpose, usual};
use qf_types::{ErrorCode, Failure, now};
use qf_volume::Volume;
use serde_json::{Value, json};

use crate::care;
use crate::{
    address, alerts, backup, certificates, egress, external, fetch, forward, guard, kms, library,
    logs, machine, manner, proof, root, secrets, signer, sites, system, updates, usage,
};

/// Describes everything.
pub fn describe() -> Result<String, Failure> {
    let confirmed = read()?;
    let present = usage::present();
    let cubes = Cube::all()?;
    let cubes: Vec<Value> = cubes
        .iter()
        .map(|one| {
            let mut data = cube(one);
            data["usage"] = json!(present(one.name()));
            data
        })
        .collect();
    let volumes: Vec<Value> = Volume::all()?.iter().map(volume).collect();
    let connections: Vec<Value> = confirmed
        .connections
        .iter()
        .map(|rule| {
            json!({ "from": rule.from.as_str(), "to": rule.to.as_str(), "port": rule.port.to_string() })
        })
        .collect();
    let exits = confirmed.exits.iter();
    let exits: Vec<Value> = exits
        .map(|exit| json!({ "from": exit.from.as_str(), "to": exit.to.to_string() }))
        .collect();
    let ports = confirmed.entries.iter();
    let ports: Vec<Value> = ports
        .map(|entry| {
            json!({
                "port": entry.port.to_string(),
                "cube": entry.cube.as_str(),
                "at": entry.at.get(),
                "proxyProtocol": entry.proxy_protocol,
            })
        })
        .collect();
    let sites = confirmed.sites.iter();
    let sites: Vec<Value> = sites
        .map(|site| {
            let automatic = proof::load(&site.name).is_ok_and(|stored| stored.automatic);
            json!({
                "name": site.name,
                "cube": site.cube.as_str(),
                "port": site.port.get(),
                "manner": manner::data(site),
                "daysLeft": proof::days_left(&site.name).ok(),
                "automatic": automatic,
                "trouble": certificates::trouble(&site.name).filter(|_| automatic),
                "problem": sites::problem(&site.name),
            })
        })
        .collect();
    let [updates, window] = updates::data()?;
    let data = json!({
        "protected": confirmed.protected,
        "revision": confirmed.revision,
        "halted": halted(),
        "virtualization": has_support(),
        "host": usage::server(),
        "cubes": cubes,
        "volumes": volumes,
        "partitions": json!({
            "names": qf_storage::opened(),
            "cubes": usual(Purpose::Cubes)?,
            "machines": usual(Purpose::Machines)?,
        }),
        "secrets": secrets::data()?,
        "stock": STOCK,
        "images": library::data()?,
        "fetch": fetch::data(),
        "ownKey": signer::name()?.map(|name| name.to_string()),
        "connections": connections,
        "egress": egress::data(),
        "exits": exits,
        "ports": ports,
        "sites": sites,
        "address": address::data(&confirmed),
        "keys": keys(&confirmed)?,
        "accounts": accounts(&confirmed),
        "external": external::data(&confirmed)?,
        "kms": kms::connection()?,
        "logs": room(),
        "forwarding": forward::data()?,
        "guard": guard::data()?,
        "storage": root::revision()?,
        "backup": backup::overview()?,
        "alerts": alerts::data()?,
        "care": care::overview()?,
        "software": system::overview()?,
        "updates": updates,
        "window": window,
    });
    Ok(data.to_string())
}

fn cube(cube: &Cube) -> Value {
    let report = status(cube);
    let mut data = match &report {
        Ok(report) => running(report),
        // Its first start has not come far enough.
        Err(failure) if failure.code() == ErrorCode::Invalid => {
            json!({ "state": "new", "detail": failure.to_string() })
        }
        // An unclear state is shown as such, never as "ended".
        Err(failure) => json!({ "state": "unclear", "detail": failure.to_string() }),
    };
    data["name"] = cube.name().as_str().into();
    data["wanted"] = cube.is_wanted().into();
    data["former"] = cube.has_former().into();
    data["command"] = has_command(cube).into();
    (data["machine"], data["extends"]) = machine::data(cube);
    data["care"] = care::about(cube).unwrap_or(Value::Null);
    data["backup"] = json!(backup::scope(cube.name()).ok());
    data
}

fn running(report: &Report) -> Value {
    let mut data = json!({
        "instance": report.instance,
        "label": report.label,
        "image": report.image,
        "signer": report.signer,
        "identity": report.identity,
        "memoryLimitMib": report.memory_limit_mib,
        "waiting": report.waiting,
        "health": report.health,
        "planned": report.planned,
        "quarantine": report.quarantine,
    });
    match &report.state {
        State::Starting => data["state"] = "starting".into(),
        State::Ending => data["state"] = "ending".into(),
        State::Ended(end) => {
            let state = match (&report.waiting, &report.planned) {
                (Some(_), _) => "waiting",
                (None, Some(_)) => "planned",
                (None, None) => "ended",
            };
            data["state"] = state.into();
            data["detail"] = end.to_string().into();
        }
        State::Running {
            seconds,
            memory_mib,
            supervised,
            ..
        } => {
            data["state"] = "running".into();
            data["seconds"] = (*seconds).into();
            data["memoryMib"] = (*memory_mib).into();
            data["supervised"] = (*supervised).into();
        }
    }
    data
}

fn volume(volume: &Volume) -> Value {
    let key = volume.key();
    json!({
        "cube": volume.cube.as_str(),
        "name": volume.name.as_str(),
        "sizeMib": volume.size_mib(),
        "filledMib": volume.filled_mib(),
        "inUse": volume.is_open(),
        "partition": volume.place().map(ToString::to_string),
        "key": key.kms.key,
        "kms": key.kms.address,
    })
}

fn keys(confirmed: &Confirmed) -> Result<Vec<String>, Failure> {
    let keys = confirmed.keys()?;
    Ok(keys
        .iter()
        .map(|key| key.fingerprint().to_string())
        .collect())
}

fn accounts(confirmed: &Confirmed) -> Vec<Value> {
    let accounts = confirmed.accounts.iter();
    accounts
        .map(|account| {
            let service = confirmed.service.as_deref();
            let roles = match (account.groups(), service) {
                (Some(groups), Some(service)) => service.roles(groups),
                _ => account.roles.clone(),
            };
            json!({
                "name": account.name(),
                "roles": roles,
                "key": account.has_key(),
                "external": account.external.as_ref().map(|one| &one.subject),
                "groups": account.groups(),
            })
        })
        .collect()
}

fn room() -> Value {
    match Room::of(&logs::Disk, now()) {
        Ok(room) => json!({
            "folder": room.folder.display().to_string(),
            "level": room.level().name(),
            "detail": room.describe(),
        }),
        Err(failure) => json!({ "folder": "", "level": "full", "detail": failure.to_string() }),
    }
}
