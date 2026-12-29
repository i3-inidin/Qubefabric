//! Starts a new run of a Cube.

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};

use qf_crypto::random_name;
use qf_service::boot;
use qf_supply::{Approval, Image, Trust};
use qf_types::{ErrorCode, Failure, Generation, OrFail};

use crate::bundle;
use crate::cube::{Cube, Lock};
use crate::manifest::Manifest;
use crate::process::stop_signal;
use crate::record::{End, Phase, Record};
use crate::runc;
use crate::status::{Observed, observe, unclear};
use crate::supervise::STARTED;
use crate::unpack::USERS;

/// User numbers for Cubes: 0x70000000 to 0x7FFFFFFF. Other programs that hand
/// out user numbers, such as systemd and adduser, stay below. The last block
/// belongs to the services of Qubefabric.
const FIRST_USER: u32 = 0x7000_0000;
const CUBE_LIMIT: u32 = 4095;

/// Starts the Cube with an image from the given folder and returns the name of
/// the new run. On return the program is running. The image must be signed by a
/// key from `trust`.
///
/// # Errors
///
/// Fails without a trace of a running program if anything is wrong with the
/// server, the image or the manifest, or if the Cube is already running.
pub fn start(
    cube: &Cube,
    manifest: &Manifest,
    images: &Path,
    trust: &Trust,
) -> Result<String, Failure> {
    check_server()?;
    let approval = trust.approve(images, &manifest.image)?;
    let image = Image::open(images, &approval)?;
    let signal = stop_signal(image.defaults().stop_signal.as_deref())?;

    cube.create_folder()?;
    let _lock = cube.lock(Lock::Start)?;
    let previous = Record::load(cube)?;
    if let Some(record) = &previous {
        clear(cube, record)?;
    }
    let mut record = reserve(cube, previous.as_ref(), manifest, &approval, signal)?;
    let instance = cube.instance(record.generation);

    let result = bundle::build(cube, &instance, &image, manifest, record.first_user)
        .and_then(|user| {
            record.user = Some(user);
            record.save(cube)
        })
        .and_then(|()| launch(cube));
    if let Err(failure) = result {
        // Leave nothing behind, then note why. Without a completed cleanup
        // nothing is noted: the end would not be certain.
        let noted = runc::delete(cube, &instance)
            .and_then(|()| bundle::remove(cube))
            .and_then(|()| record.finish(cube, End::StartFailed(failure.to_string())));
        return Err(match noted {
            Ok(()) => failure,
            Err(rest) => {
                let text = format!("{failure}\nCleaning up failed as well: {rest}");
                Failure::new(ErrorCode::UnknownOutcome, text)
            }
        });
    }
    Ok(instance)
}

pub(crate) fn check_server() -> Result<(), Failure> {
    if !rustix::process::geteuid().is_root() {
        let text = "starting a Cube needs root rights";
        return Err(Failure::new(ErrorCode::Denied, text));
    }
    if !Path::new("/sys/fs/cgroup/cgroup.controllers").is_file() {
        let text = "this server lacks cgroup version 2";
        return Err(Failure::new(ErrorCode::Unavailable, text));
    }
    runc::check()
}

/// Makes sure that the previous run is over, and removes its remains.
fn clear(cube: &Cube, record: &Record) -> Result<(), Failure> {
    match observe(cube, record)? {
        Observed::Recorded(_) => Ok(()),
        Observed::Gone => runc::delete(cube, &cube.instance(record.generation)),
        Observed::Remains => Err(unclear(cube)),
        Observed::Starting | Observed::Alive { .. } | Observed::Ending => Err(Failure::new(
            ErrorCode::Conflict,
            format!("cube {} is already running", cube.name()),
        )),
    }
}

/// Assigns the next generation and user numbers no other Cube has.
fn reserve(
    cube: &Cube,
    previous: Option<&Record>,
    manifest: &Manifest,
    approval: &Approval,
    stop_signal: i32,
) -> Result<Record, Failure> {
    let _lock = Cube::lock_allocation()?;
    let first_user = match previous {
        Some(record) => record.first_user,
        None => free_users(cube)?,
    };
    let generation = Generation::new(previous.map_or(0, |record| record.generation))
        .next()
        .ok_or_else(|| Failure::new(ErrorCode::Exhausted, "no more generations"))?;
    let record = Record {
        generation: generation.get(),
        instance: random_name()?,
        boot: boot()?,
        image: approval.digest().to_string(),
        signer: approval.signer().to_string(),
        identity: None,
        first_user,
        user: None,
        memory_mib: manifest.memory_mib,
        stop_signal,
        stop_timeout_seconds: manifest.stop_timeout_seconds,
        phase: Phase::Starting,
    };
    record.save(cube)?;
    Ok(record)
}

fn free_users(cube: &Cube) -> Result<u32, Failure> {
    let mut used = Vec::new();
    for other in Cube::all()? {
        if other.name() != cube.name() {
            used.extend(Record::load(&other)?.map(|record| record.first_user));
        }
    }
    (0..CUBE_LIMIT)
        .map(|index| FIRST_USER + index * USERS)
        .find(|first| !used.contains(first))
        .ok_or_else(|| Failure::new(ErrorCode::Exhausted, "too many Cubes on this server"))
}

/// Starts the supervisor as a separate process and waits for its answer.
fn launch(cube: &Cube) -> Result<(), Failure> {
    let what = "cannot start the supervisor";
    let program = std::env::current_exe().or_fail(ErrorCode::Unavailable, what)?;
    let mut child = Command::new(program)
        .args(["supervise", cube.name().as_str()])
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .or_fail(ErrorCode::Unavailable, what)?;
    let mut answer = String::new();
    if let Some(output) = child.stdout.take() {
        BufReader::new(output)
            .read_line(&mut answer)
            .or_fail(ErrorCode::UnknownOutcome, what)?;
    }
    match answer.trim() {
        STARTED => Ok(()),
        "" => Err(Failure::new(
            ErrorCode::UnknownOutcome,
            "the supervisor ended early",
        )),
        reason => Err(Failure::new(ErrorCode::Invalid, reason)),
    }
}
