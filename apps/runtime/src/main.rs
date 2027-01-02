//! `qf-runtime`, the part of Qubefabric that needs root rights.
//!
//! It is called by the service `qf-host` with checked, positional arguments,
//! after a person has signed in and confirmed. It does not check that again:
//! whoever can start it with root rights already controls the server.

mod accounts;
mod address;
mod admission;
mod alerts;
mod assist;
mod backup;
mod care;
mod certificates;
mod commands;
mod connections;
mod egress;
mod envoy;
mod external;
mod fetch;
mod forward;
mod guard;
mod hidden;
mod image;
mod internet;
mod job;
mod keys;
mod kms;
mod library;
mod logs;
mod machine;
mod manner;
mod overview;
mod ports;
mod proof;
mod removal;
mod root;
mod routes;
mod secrets;
mod server;
mod signer;
mod sites;
mod storage;
mod suggest;
mod system;
mod tell;
mod updates;
mod usage;
mod volumes;

use std::io::{Read, Write};
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;

use admission::{Desk, admit_gateway};
use keys::trust;
use kms::{Vault, Wanted};
use proof::Proof;
use qf_audit::{Entry, Journal, Step, Writer};
use qf_capability::{Connection, Entry as Door, Exit, Port, Site};
use qf_crypto::{Fingerprint, PublicKey};
use qf_runtime::{
    Cube, Manifest, Stopped, keep_gateway, output, preview_start, preview_stop, resume, revision,
    shut_down, start, status, stop, supervise, watch,
};
use qf_types::{ErrorCode, Failure, Id, OrFail};

/// Exit codes that `qf` passes on.
const FAILED: u8 = 1;
const NOT_AVAILABLE: u8 = 3;
const STILL_RUNNING: u8 = 4;

/// Largest manifest or key.
const INPUT_LIMIT: u64 = 3 * 1024 * 1024;

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect();
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let result = match words.as_slice() {
        ["check", "update-force", whom] => updates::check_force(whom).and_then(|text| say(&text)),
        ["check", order @ ..] => base(order)
            .and_then(|base| Ok((base, check(order)?)))
            .and_then(|(base, text)| say(&format!("{base}\n{text}"))),
        order => run(order),
    };
    result.unwrap_or_else(|failure| {
        let _ = writeln!(std::io::stderr(), "{failure}");
        let missing = failure.is_missing_function();
        ExitCode::from(if missing { NOT_AVAILABLE } else { FAILED })
    })
}

/// Names the state an order depends on, in one line. Read before anything else,
/// so that a change in the meantime is noticed.
fn base(words: &[&str]) -> Result<String, Failure> {
    let server = || {
        let state = qf_quorum::read()?;
        Ok::<_, Failure>(format!("{}/{}/{}", state.host, state.epoch, state.revision))
    };
    match words {
        ["start", name, ..] => Ok(format!("{} {}", server()?, revision(&cube(name)?)?)),
        ["stop" | "force-end", name] => revision(&cube(name)?),
        ["cube-remove", name] => Ok(format!(
            "{} {}",
            server()?,
            removal::revision(&cube(name)?)?
        )),
        ["secret-set" | "secret-remove", name] => secrets::revision(name),
        ["image-fetch", _] => Ok("fetch".to_owned()),
        ["image-cancel"] => Ok(fetch::revision()),
        ["image-accept" | "image-remove", image] => {
            Ok(format!("{} {}", server()?, library::revision(image)?))
        }
        [
            "command-run" | "command-cancel" | "cube-confine" | "cube-release",
            ..,
        ] => commands::base(words),
        [
            "care-set" | "care-plan" | "care-now" | "care-install" | "care-known",
            ..,
        ] => care::base(words),
        ["kms-set"] => kms::revision(),
        ["storage-set", _] => root::revision(),
        ["log-move", _] => logs::revision(),
        ["gateway-limit", ..] => Ok(egress::limits_revision()),
        ["gateway-restart"] => Ok(egress::revision()),
        ["volume-delete", cube, name] => volumes::revision(cube, name),
        ["trust"] | ["distrust", _] | ["allow" | "withdraw", ..] => server(),
        [
            "internet-allow" | "internet-withdraw" | "port-open" | "port-close",
            ..,
        ] => server(),
        ["site-add" | "site-certificate" | "site-remove", ..] => server(),
        ["site-shape" | "site-visitor" | "site-visitor-remove", ..] => manner::base(words),
        ["address-set", _] | ["address-clear"] => server(),
        ["site-authority", _] => certificates::revision(),
        [
            "alerts-set" | "alerts-off" | "alerts-test" | "alerts-rules",
            ..,
        ] => alerts::revision(),
        [
            "account-add" | "account-roles" | "account-key" | "account-remove" | "passkey-invite"
            | "passkey-remove",
            ..,
        ] => server(),
        words if backup::knows(words) => backup::base(words),
        words if storage::knows(words) => storage::base(words),
        words if external::knows(words) => external::base(),
        words if assist::knows(words) => assist::base(),
        words if system::knows(words) => system::base(words),
        ["guard-set" | "guard-keep" | "guard-harden", ..] => guard::base(),
        [
            "log-keep" | "log-forward" | "log-forward-off" | "log-forward-test",
            ..,
        ] => forward::base(),
        words => updates::base(words),
    }
}

/// Says what an order would do.
fn check(words: &[&str]) -> Result<String, Failure> {
    match words {
        ["start", name, images] => {
            let manifest = Manifest::parse(&input()?)?;
            let cube = cube(name)?;
            if !manifest.volumes.is_empty() {
                kms::needed()?;
            }
            secrets::needed(&manifest)?;
            let text = preview_start(&cube, &manifest, Path::new(images), &trust()?)?;
            Ok(format!("{text}\n{}", connections::about(cube.name())?))
        }
        ["stop", name] => preview_stop(&cube(name)?, false),
        ["force-end", name] => preview_stop(&cube(name)?, true),
        ["cube-remove", name] => removal::preview(&cube(name)?),
        ["secret-set", name] => secrets::preview_set(name, &input()?),
        ["secret-remove", name] => secrets::preview_remove(name),
        ["image-fetch", name] => fetch::preview(name, &input()?),
        ["image-cancel"] => fetch::preview_cancel(),
        ["image-accept", image] => library::preview_accept(image),
        ["image-remove", image] => library::preview_remove(image),
        [
            "command-run" | "command-cancel" | "cube-confine" | "cube-release",
            ..,
        ] => commands::check(words),
        [
            "care-set" | "care-plan" | "care-now" | "care-install" | "care-known",
            ..,
        ] => care::check(words),
        ["kms-set"] => kms::preview(&Wanted::parse(&input()?)?),
        ["storage-set", to] => root::preview(to),
        ["log-move", to] => logs::preview(to),
        ["gateway-limit", memory, processor] => egress::preview_limits(memory, processor),
        ["gateway-restart"] => egress::preview_restart(),
        ["volume-delete", cube, name] => volumes::preview_delete(cube, name),
        ["trust"] => keys::preview_trust(&PublicKey::from_pem(&input()?)?),
        ["distrust", key] => keys::preview_distrust(&Fingerprint::parse(key)?),
        ["allow", from, to, port] => {
            connections::preview_allow(&Connection::parse(from, to, port)?)
        }
        ["withdraw", from, to, port] => {
            connections::preview_withdraw(&Connection::parse(from, to, port)?)
        }
        ["internet-allow", from, to] => internet::preview_allow(&Exit::parse(from, to)?),
        ["internet-withdraw", from, to] => internet::preview_withdraw(&Exit::parse(from, to)?),
        ["port-open", port, cube, at, how] => {
            ports::preview_open(&Door::parse(port, cube, at, how)?)
        }
        ["port-close", port] => ports::preview_close(Port::parse(port)?),
        ["site-add", name, cube, port] => {
            let site = Site::parse(name, cube, port)?;
            sites::preview_add(&site, &Proof::parse(&input()?, &site.name)?)
        }
        ["site-certificate", name] => {
            let name = Site::name(name)?;
            sites::preview_certificate(&name, &Proof::parse(&input()?, &name)?)
        }
        ["site-remove", name] => sites::preview_remove(&Site::name(name)?),
        ["site-shape" | "site-visitor", _] => manner::check(words, &input()?),
        ["site-visitor-remove", ..] => manner::check(words, &[]),
        ["site-authority", address] => certificates::preview(address, &input()?),
        ["address-set", name] => {
            let name = address::name(name)?;
            address::preview_set(&name, &Proof::parse(&input()?, &name)?)
        }
        ["address-clear"] => address::preview_clear(),
        ["alerts-set", _] => alerts::check(words, &input()?),
        ["alerts-off" | "alerts-test" | "alerts-rules", ..] => alerts::check(words, &[]),
        ["account-add", name] => accounts::preview_add(name, &input()?),
        ["account-roles", name] => accounts::preview_roles(name, &input()?),
        ["account-key", name] => accounts::preview_key(name, &input()?),
        ["account-remove", name] => accounts::preview_remove(name),
        ["passkey-invite", account, name] => accounts::preview_invite(account, name),
        ["passkey-remove", account, name] => accounts::preview_remove_passkey(account, name),
        words if backup::knows(words) => backup::check(words),
        words if storage::knows(words) => storage::check(words),
        words if external::knows(words) => external::check(words),
        words if assist::knows(words) => assist::check(words),
        words if system::knows(words) => system::check(words),
        ["guard-set" | "guard-keep" | "guard-harden", ..] => guard::check(words),
        ["log-forward"] => forward::check(words, &input()?),
        ["log-keep" | "log-forward-off" | "log-forward-test", ..] => forward::check(words, &[]),
        words => updates::check(words),
    }
}

fn run(words: &[&str]) -> Result<ExitCode, Failure> {
    match words {
        ["start", name, images] => {
            let manifest = Manifest::parse(&input()?)?;
            let images = Path::new(images);
            sites::prepare(cube(name)?.name())?;
            let instance = start(&cube(name)?, &manifest, images, &trust()?, &Vault)?;
            say(&format!("cube {name} is running as {instance}"))
        }
        ["status", name] => {
            let cube = cube(name)?;
            let about = connections::about(cube.name())?;
            say(&format!("{}\n{about}", status(&cube)?))
        }
        ["stop", name] => stopped(name, false),
        ["force-end", name] => stopped(name, true),
        ["cube-remove", name] => say(&removal::carry_out(&cube(name)?)?),
        ["secret-set", name] => say(&secrets::set(name, &input()?)?),
        ["secret-remove", name] => say(&secrets::remove(name)?),
        ["secrets"] => say(&secrets::list()?),
        ["images"] => say(&library::list()?),
        ["image-fetch", name] => say(&fetch::begin(name, &input()?)?),
        ["image-work", name] => fetch::work(name, &input()?).map(|()| ExitCode::SUCCESS),
        ["image-cancel"] => say(&fetch::cancel()?),
        ["image-accept", image] => say(&library::accept(image)?),
        ["image-remove", image] => say(&library::remove(image)?),
        ["usage"] => say(&usage::course(None).to_string()),
        ["usage", "internet"] => say(&usage::course(Some(&Id::internet())).to_string()),
        ["usage", name] => say(&usage::course(Some(cube(name)?.name())).to_string()),
        ["output", name, last, find] => {
            let last = last
                .parse()
                .or_fail(ErrorCode::Invalid, "number of lines")?;
            say(&output(&cube(name)?, last, find)?)
        }
        [
            "command-run" | "command-cancel" | "commands" | "cube-confine" | "cube-release",
            ..,
        ] => say(&commands::run(words)?),
        ["attend", name, by, seconds] => {
            commands::attend(name, by, seconds).map(|()| ExitCode::SUCCESS)
        }
        ["care-work", ..] => care::work(words).map(|()| ExitCode::SUCCESS),
        [
            "care" | "care-set" | "care-plan" | "care-now" | "care-install" | "care-known",
            ..,
        ] => say(&care::run(words)?),
        ["gateway"] => keep_gateway(admit_gateway).map(|()| ExitCode::SUCCESS),
        ["watch"] => {
            std::thread::spawn(usage::keep);
            std::thread::spawn(backup::keep);
            std::thread::spawn(certificates::keep);
            std::thread::spawn(alerts::keep);
            std::thread::spawn(care::keep);
            std::thread::spawn(system::keep);
            std::thread::spawn(storage::keep);
            std::thread::spawn(guard::keep);
            std::thread::spawn(forward::keep);
            std::thread::spawn(care::watch_behavior);
            watch(Arc::new(logs::Disk)).map(|()| ExitCode::SUCCESS)
        }
        ["resume", name] => {
            sites::prepare(cube(name)?.name())?;
            let instance = resume(&cube(name)?, &trust()?, &Vault, |instance| {
                record(name, instance)
            })?;
            say(&format!("cube {name} is running as {instance}"))
        }
        ["shutdown"] => {
            // Restarting the services alone does not concern the Cubes.
            if !server::is_shutting_down()? {
                return Ok(ExitCode::SUCCESS);
            }
            say(&shut_down()?.join("\n"))
        }
        ["supervise", name] => {
            supervise(&cube(name)?, &Desk, std::io::stdout()).map(|()| ExitCode::SUCCESS)
        }
        ["trust"] => {
            let key = PublicKey::from_pem(&input()?)?;
            keys::add(&key)?;
            let name = key.fingerprint();
            say(&format!("images signed by {name} are now accepted"))
        }
        ["distrust", key] => {
            keys::remove(&Fingerprint::parse(key)?)?;
            say(&format!(
                "images signed by {key} are no longer accepted, running Cubes continue"
            ))
        }
        ["trusted"] => say(&keys::list()?),
        ["allow", from, to, port] => say(&connections::allow(&Connection::parse(from, to, port)?)?),
        ["withdraw", from, to, port] => {
            say(&connections::withdraw(&Connection::parse(from, to, port)?)?)
        }
        ["connections"] => say(&connections::list()?),
        ["connection-log", name] => {
            let name = Id::parse(name).or_fail(ErrorCode::Invalid, "invalid Cube name")?;
            say(&connections::log(&name)?)
        }
        ["internet-allow", from, to] => say(&internet::allow(&Exit::parse(from, to)?)?),
        ["internet-withdraw", from, to] => say(&internet::withdraw(&Exit::parse(from, to)?)?),
        ["port-open", port, cube, at, how] => {
            say(&ports::open(&Door::parse(port, cube, at, how)?)?)
        }
        ["port-close", port] => say(&ports::close(Port::parse(port)?)?),
        ["site-add", name, cube, port] => {
            let site = Site::parse(name, cube, port)?;
            say(&sites::add(&site, &Proof::parse(&input()?, &site.name)?)?)
        }
        ["site-certificate", name] => {
            let name = Site::name(name)?;
            say(&sites::replace(&name, &Proof::parse(&input()?, &name)?)?)
        }
        ["site-remove", name] => say(&sites::remove(&Site::name(name)?)?),
        ["site-shape" | "site-visitor", _] => say(&manner::run(words, &input()?)?),
        ["site-visitor-remove", ..] => say(&manner::run(words, &[])?),
        ["site-authority", address] => say(&certificates::set(address, &input()?)?),
        ["sites"] => say(&sites::list()?),
        ["address-set", name] => {
            let name = address::name(name)?;
            say(&address::set(&name, &Proof::parse(&input()?, &name)?)?)
        }
        ["address-clear"] => say(&address::clear()?),
        ["alerts-set", _] => say(&alerts::run(words, &input()?)?),
        ["alerts" | "alerts-off" | "alerts-test" | "alerts-rules", ..] => {
            say(&alerts::run(words, &[])?)
        }
        ["sites-anew"] => sites::prepare(&Id::ingress()).map(|()| ExitCode::SUCCESS),
        ["internet"] => say(&internet::list()?),
        ["kms-set"] => say(&kms::set(&Wanted::parse(&input()?)?)?),
        ["storage"] => say(&storage::data()?.to_string()),
        ["storage-set", to] => say(&root::set(to)?),
        ["log-move", to] => say(&logs::relocate(to)?),
        ["gateway-limit", memory, processor] => say(&egress::limit(memory, processor)?),
        ["gateway-restart"] => say(&egress::restart()?),
        ["kms"] => say(&kms::status()?),
        ["kms-access"] => say(&kms::repair()?),
        ["kms-certificate"] => say(&kms::certificate()?),
        ["volumes"] => say(&volumes::list()?),
        ["volume-delete", cube, name] => say(&volumes::remove(cube, name)?),
        ["server"] => say(&server::describe()?),
        ["overview"] => say(&overview::describe()?),
        ["image", folder] => say(&image::describe(folder)?),
        ["suggest", image, name] => say(&suggest::describe(image, name)?),
        ["account-add", name] => say(&accounts::add(name, &input()?)?),
        ["account-roles", name] => say(&accounts::set_roles(name, &input()?)?),
        ["account-key", name] => say(&accounts::replace_key(name, &input()?)?),
        ["account-remove", name] => say(&accounts::remove(name)?),
        ["passkey-add", account] => say(&accounts::add_passkey(account, &input()?)?),
        ["passkey-remove", account, name] => say(&accounts::remove_passkey(account, name)?),
        ["backup-work" | "return-work" | "export-work", ..] => {
            backup::work(words).map(|()| ExitCode::SUCCESS)
        }
        words if backup::knows(words) => say(&backup::run(words)?),
        ["storage-open"] => qf_storage::open_all().map(|()| ExitCode::SUCCESS),
        ["volume-work", ..] => storage::work(words).map(|()| ExitCode::SUCCESS),
        words if storage::knows(words) => say(&storage::run(words)?),
        words if external::knows(words) => say(&external::run(words)?),
        ["assist-work", account] => assist::work(account).map(|()| ExitCode::SUCCESS),
        words if assist::knows(words) => say(&assist::run(words)?),
        ["machine-screen", name] => say(&machine::screen(name, &input()?, false)?),
        ["machine-screen", name, "wait"] => say(&machine::screen(name, &input()?, true)?),
        ["machine-press", name] => say(&machine::press(name, &input()?)?),
        ["system-work", ..] => system::work(words).map(|()| ExitCode::SUCCESS),
        words if system::knows(words) => say(&system::run(words)?),
        ["guard-set" | "guard-keep" | "guard-harden", ..] => say(&guard::run(words)?),
        ["log-forward"] => say(&forward::run(words, &input()?)?),
        ["log-keep" | "log-forward-off" | "log-forward-test", ..] => {
            say(&forward::run(words, &[])?)
        }
        words => say(&updates::run(words)?),
    }
}

fn stopped(name: &str, force: bool) -> Result<ExitCode, Failure> {
    match stop(&cube(name)?, force)? {
        Stopped::Ended(end) => say(&format!("cube {name} has ended, {end}")),
        Stopped::NeverRan => say(&format!("cube {name} is not started any more")),
        Stopped::StillRunning { seconds, noticed } => {
            let advice = if noticed {
                "It was asked to stop. Wait for it, or end it now and lose unsaved work:"
            } else {
                "Its program does not react to the stop signal. To end it, unsaved work is lost:"
            };
            let _ = writeln!(
                std::io::stderr(),
                "cube {name} is still running after {seconds} s and was not harmed.\n\
                 {advice}\n  qf cube stop {name} --force"
            );
            Ok(ExitCode::from(STILL_RUNNING))
        }
    }
}

/// Nobody has ordered this start, but it must be possible to find out about it.
fn record(name: &str, instance: &str) -> Result<(), Failure> {
    Writer.record(Entry {
        actor: "server".to_owned(),
        action: "start-again".to_owned(),
        target: format!("cube {name}"),
        order: String::new(),
        step: Step::Done,
        detail: format!("as {instance}"),
    })
}

/// Reads a manifest or key. It comes with the order and not as a file name, so
/// that what was shown and what is used cannot differ.
fn input() -> Result<Vec<u8>, Failure> {
    let mut data = Vec::new();
    std::io::stdin()
        .take(INPUT_LIMIT)
        .read_to_end(&mut data)
        .or_fail(ErrorCode::Invalid, "cannot read the order")?;
    Ok(data)
}

fn cube(name: &str) -> Result<Cube, Failure> {
    let name = Id::parse(name).or_fail(ErrorCode::Invalid, "invalid Cube name")?;
    if name.is_internet() {
        let text = "the name internet stands for the internet, please choose another one";
        return Err(Failure::new(ErrorCode::Invalid, text));
    }
    Ok(Cube::new(name))
}

fn unknown() -> Failure {
    Failure::new(ErrorCode::Invalid, "please use qf")
}

fn say(text: &str) -> Result<ExitCode, Failure> {
    writeln!(std::io::stdout(), "{text}").or_fail(ErrorCode::Unavailable, "cannot write")?;
    Ok(ExitCode::SUCCESS)
}
