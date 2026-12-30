//! Replaces the programs of Qubefabric itself, while all Cubes keep running.

use std::thread::sleep;
use std::time::{Duration, Instant};

use qf_audit::{Entry, Journal, Step, Writer};
use qf_service::Service;
use qf_types::{ErrorCode, Failure, OrFail};

use crate::place::{UNIT, is_installed, relies_on_chip, unit};
use crate::version::{FORMAT, Version, in_use, tidy};
use crate::{confirm, say, system};

/// How long the services may take until all of them work.
const PATIENCE: Duration = Duration::from_secs(30);
/// How long they have to work without an interruption until that counts.
const PROBATION: Duration = Duration::from_secs(5);

/// Replaces the installed version by the one this program belongs to.
pub fn update() -> Result<(), Failure> {
    let now = installed()?;
    let new = Version::own()?;
    if new.is_installed() {
        let text = "please call qf-setup from the folder with the new version";
        return Err(Failure::new(ErrorCode::Invalid, text));
    }
    if new.id == now.id {
        if !now.has_unit() {
            say("the power failed during the last update, which is finished now");
            return switch(&now, Version::previous()?.as_ref());
        }
        say(&format!("version {} is installed already", now.id));
        return Ok(());
    }
    if now.format()? > FORMAT {
        return Err(unreadable(&new));
    }
    confirm(&format!("{}\n{EFFECT}", names("Update", &now, &new)))?;
    let new = new
        .install(&unit(relies_on_chip()))
        .or_fail(ErrorCode::Unavailable, "cannot copy the programs")?;
    exchange(&now, &new)
}

/// Returns to the version before.
pub fn back() -> Result<(), Failure> {
    let now = installed()?;
    // Both are the same after a power failure in the middle of an exchange.
    let Some(before) = Version::previous()?.filter(|before| before.id != now.id) else {
        let text = "there is no earlier version on this server";
        return Err(Failure::new(ErrorCode::Invalid, text));
    };
    if before.format()? < now.format()? {
        return Err(unreadable(&before));
    }
    confirm(&format!("{}\n{EFFECT}", names("Return", &now, &before)))?;
    exchange(&now, &before)
}

const EFFECT: &str = "\
Cubes     keep running, and so do connections between them and with the internet
Pause     for a few seconds nobody can sign in, nothing is started, and no new
          connection may be opened. Everybody has to sign in again after that
If not    if a service does not work afterwards, everything returns to the
          present version by itself";

fn names(what: &str, from: &Version, to: &Version) -> String {
    format!(
        "{what:<10}Qubefabric prototype from {} to {}",
        from.id, to.id
    )
}

fn installed() -> Result<Version, Failure> {
    system::as_root()?;
    if !is_installed() {
        let text = "Qubefabric is not installed here";
        return Err(Failure::new(ErrorCode::Invalid, text));
    }
    Version::current()
}

fn unreadable(version: &Version) -> Failure {
    let text = format!(
        "version {} cannot read the data that are stored now",
        version.id
    );
    Failure::new(ErrorCode::Conflict, text)
}

fn exchange(from: &Version, to: &Version) -> Result<(), Failure> {
    let earlier = Version::previous()?;
    let noted = record(Step::Confirmed, from, to, "");
    if let Err(failure) = &noted {
        // The present version may be broken so badly that it cannot write the
        // audit. It must be possible to replace it then.
        if works(from).is_ok() {
            return Err(failure.clone());
        }
        say(&format!("Note: the audit is written later, {failure}"));
    }
    let failure = match switch(to, Some(from)) {
        Ok(()) => {
            let late = match noted {
                Ok(()) => Ok(()),
                Err(_) => record(Step::Confirmed, from, to, "the former version did not work"),
            };
            if late
                .and_then(|()| record(Step::Done, from, to, ""))
                .is_err()
            {
                say("WARNING: the result could not be recorded in the audit");
            }
            // It costs only space.
            if let Err(failure) = tidy() {
                say(&format!("Note: {failure}"));
            }
            say(&format!(
                "Version {} is in use. Running Cubes keep some parts of the earlier one until \
                 their next start, see: qf server\nTo return to it: qf-setup back",
                to.id
            ));
            return Ok(());
        }
        Err(failure) => failure,
    };
    let text = match switch(from, earlier.as_ref()) {
        Ok(()) => format!("{failure}\nEverything has returned to version {}", from.id),
        Err(rest) => format!(
            "{failure}\nReturning to version {} did not work either: {rest}\n\
             Cubes keep running. To see why: journalctl -u {UNIT}",
            from.id
        ),
    };
    let _ = record(Step::Failed, from, to, &text);
    Err(Failure::new(failure.code(), text))
}

/// Uses this version from now on, with that one to return to.
fn switch(to: &Version, before: Option<&Version>) -> Result<(), Failure> {
    let what = "cannot exchange the programs";
    to.choose(before).or_fail(ErrorCode::Unavailable, what)?;
    system::systemctl(&["daemon-reload"])?;
    // After several crashes in a row the system would refuse to start it.
    let _ = system::systemctl(&["reset-failed", UNIT]);
    system::systemctl(&["restart", UNIT])?;
    let began = Instant::now();
    let mut since = None;
    loop {
        match works(to) {
            Ok(()) => {
                let since = since.get_or_insert_with(Instant::now);
                if since.elapsed() >= PROBATION {
                    return Ok(());
                }
            }
            Err(failure) => {
                since = None;
                if began.elapsed() >= PATIENCE {
                    let text = format!("version {} does not work: {failure}", to.id);
                    return Err(Failure::new(ErrorCode::Unavailable, text));
                }
            }
        }
        sleep(Duration::from_millis(250));
    }
}

/// Whether every service runs from this version, and the data can be read.
fn works(version: &Version) -> Result<(), Failure> {
    let running = in_use().or_fail(ErrorCode::Unavailable, "cannot look at the services")?;
    for service in Service::STARTED.into_iter().chain([Service::Host]) {
        if !running.contains(&version.program(service.name())) {
            let text = format!("{} is not running", service.name());
            return Err(Failure::new(ErrorCode::Unavailable, text));
        }
    }
    qf_quorum::read().map(|_| ())
}

fn record(step: Step, from: &Version, to: &Version, detail: &str) -> Result<(), Failure> {
    Writer.record(Entry {
        actor: "root".to_owned(),
        action: "update-qubefabric".to_owned(),
        target: format!("version {}", to.id),
        order: String::new(),
        step,
        detail: format!("from {} {detail}", from.id).trim_end().to_owned(),
    })
}
