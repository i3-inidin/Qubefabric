//! Starts a new run of a Cube.

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};

use qf_crypto::random_name;
use qf_service::{CUBE_LIMIT, CUBE_USERS, FIRST_CUBE_USER, boot};
use qf_supply::{Approval, Image, Trust};
use qf_types::{ErrorCode, Failure, Generation, OrFail};
use qf_volume::{close_all, open_all};

use crate::bundle::{self, Data};
use crate::cleanup::clean_up;
use crate::cube::{Cube, Lock, STOCK};
use crate::extension::end_all;
use crate::given::{Safe, fetch};
use crate::group::{self, EndpointGroup};
use crate::label::Label;
use crate::manifest::Manifest;
use crate::process::stop_signal;
use crate::quarantine::refuse_isolated;
use crate::record::{End, Phase, Record};
use crate::remove::latest_generation;
use crate::room::halted;
use crate::status::{Observed, observe_alone, unclear};
use crate::supervise::STARTED;
use crate::update::{Job, held, refuse_held};
use crate::wanted::{self, Before};
use crate::watch::is_closing;
use crate::{network, runc, stock};

/// Starts the Cube with an image from the given folder and returns the name of
/// the new run. On return the program is running. The image must be signed by a
/// key from `trust`.
///
/// The server keeps a copy of the image and remembers that the Cube is supposed
/// to run, unless the manifest says otherwise.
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
    keys: &dyn Safe,
) -> Result<String, Failure> {
    refuse_held(cube.name())?;
    replace(cube, manifest, images, trust, keys, None)
}

/// The same for a Cube that was stopped for an update, for as long as nobody
/// gives that up.
pub(crate) fn replace(
    cube: &Cube,
    manifest: &Manifest,
    images: &Path,
    trust: &Trust,
    keys: &dyn Safe,
    job: Option<&Job>,
) -> Result<String, Failure> {
    check_server()?;
    let check = || {
        refuse_isolated(cube)?;
        job.map_or_else(|| refuse_held(cube.name()), Job::check)
    };
    check()?;
    // Until the run is noted, nobody else knows that the image is needed.
    let _using = stock::using()?;
    stock::keep(images, &manifest.image, trust)?;
    cube.create_folder()?;
    let _lock = cube.lock(Lock::Start)?;
    let previous = previous(cube)?;
    check()?;
    let before = wanted::remember(cube, manifest)?;
    let before = job.map_or(before, |job| Before::of(job.way_back()));
    // Opening the volumes can take a while.
    let result = check().and_then(|()| {
        let previous = previous.as_ref();
        run(cube, manifest, trust, keys, previous, |_| check())
    });
    let failure = match result {
        Err(failure) => failure,
        started => {
            // Whatever it was waiting for is over.
            wanted::note(cube, None);
            return started;
        }
    };
    if job.is_some() && check().is_err() {
        // It was stopped in the meantime, and nobody wants it to run any more.
        wanted::forget(cube)?;
        return Err(failure);
    }
    // The person knows, and trying again is up to them. But a Cube that was
    // waiting to be started by itself still does.
    if wanted::restore(cube, &before)? && !failure.is_missing_function() {
        let text = format!(
            "{failure}\nAs before, cube {} is started by itself as soon as that is possible",
            cube.name()
        );
        return Err(Failure::new(failure.code(), text));
    }
    Err(failure)
}

/// Takes over a Cube from elsewhere, for example from a backup. `fill` brings its
/// volumes and nobody can start it until then. A Cube that is wanted is started by
/// itself soon after.
///
/// # Errors
///
/// `Conflict` if it runs or is supposed to. Fails like `fill` otherwise.
pub fn adopt(
    cube: &Cube,
    manifest: &Manifest,
    images: &Path,
    trust: &Trust,
    is_wanted: bool,
    fill: impl FnOnce() -> Result<(), Failure>,
) -> Result<(), Failure> {
    let _using = stock::using()?;
    stock::keep(images, &manifest.image, trust)?;
    let is_new = !cube.exists();
    cube.create_folder()?;
    let _lock = cube.lock(Lock::Start)?;
    refuse_held(cube.name())?;
    if cube.is_wanted() {
        let text = format!("cube {} is supposed to run. Stop it first", cube.name());
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    previous(cube)?;
    if let Err(failure) = fill() {
        if is_new {
            let _ = cube.discard();
        }
        return Err(failure);
    }
    wanted::begin(cube, manifest)?;
    if is_wanted {
        wanted::remember(cube, manifest)?;
    }
    Ok(())
}

/// Starts a Cube again that is supposed to run. `about_to_run` learns the name
/// of the new run and can prevent the start.
///
/// # Errors
///
/// Fails like [`start`], or if the Cube is not supposed to run.
pub fn resume(
    cube: &Cube,
    trust: &Trust,
    keys: &dyn Safe,
    about_to_run: impl FnOnce(&str) -> Result<(), Failure>,
) -> Result<String, Failure> {
    check_server()?;
    let _lock = cube.lock(Lock::Start)?;
    if is_closing() {
        let text = "the server is shutting down";
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    refuse_held(cube.name())?;
    let manifest = wanted::manifest(cube)?;
    let previous = previous(cube)?;
    run(
        cube,
        &manifest,
        trust,
        keys,
        previous.as_ref(),
        |instance| {
            // Opening the volumes can take a while.
            if is_closing() || !cube.is_wanted() || held(cube.name())? {
                let text = "it was stopped before its program ran";
                return Err(Failure::new(ErrorCode::Conflict, text));
            }
            about_to_run(instance)
        },
    )
}

/// The latest run. It is certain that it is over, and nothing of it is left.
pub(crate) fn previous(cube: &Cube) -> Result<Option<Record>, Failure> {
    let previous = Record::load(cube)?;
    if let Some(record) = &previous {
        clear(cube, record)?;
    }
    Ok(previous)
}

fn run(
    cube: &Cube,
    manifest: &Manifest,
    trust: &Trust,
    keys: &dyn Safe,
    previous: Option<&Record>,
    about_to_run: impl FnOnce(&str) -> Result<(), Failure>,
) -> Result<String, Failure> {
    runc::check(manifest.label)?;
    let stock = Path::new(STOCK);
    let approval = trust.approve(stock, &manifest.image)?;
    let image = Image::open(stock, &approval)?;
    let signal = match &manifest.machine {
        // The signal of the image is for QEMU, which would end without the guest.
        Some(_) => stop_signal(None)?,
        None => stop_signal(image.defaults().stop_signal.as_deref())?,
    };
    let secrets = fetch(manifest, keys)?;
    let attached = manifest.extends.as_ref();
    let attached = attached.map(|one| one.attach(cube)).transpose()?;
    // Before anything is noted: waiting for the KMS is not a failed run.
    let volumes = open_all(
        cube.name(),
        &manifest.volumes,
        manifest.machine.is_some(),
        keys,
    )?;
    let mut record = match reserve(cube, previous, manifest, &approval, signal) {
        Ok(record) => record,
        Err(failure) => {
            close_all(cube.name())?;
            return Err(failure);
        }
    };
    let instance = cube.instance(record.generation);
    wanted::begin(cube, manifest)?;

    let first_user = record.first_user;
    let data = Data {
        volumes: &volumes,
        attached: attached.as_ref(),
        secrets: &secrets,
    };
    let built = bundle::build(cube, &instance, &image, manifest, &data, first_user);
    let result = built
        .and_then(|user| {
            record.user = Some(user);
            record.save(cube)
        })
        .and_then(|()| about_to_run(&instance))
        .and_then(|()| launch(cube));
    if let Err(failure) = result {
        // Leave nothing behind, then note why. Without a completed cleanup
        // nothing is noted: the end would not be certain.
        let noted = clean_up(cube, &instance)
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
    if let Some(reason) = halted() {
        let text = format!("no Cube can run at the moment: {reason}, see: qf server");
        return Err(Failure::new(ErrorCode::Blocked, text));
    }
    // Needed for most Cubes. What a single one needs is checked with it.
    runc::check(Label::L1)?;
    network::check()?;
    group::prepare()
}

/// Makes sure that the previous run is over, and removes its remains.
fn clear(cube: &Cube, record: &Record) -> Result<(), Failure> {
    match observe_alone(cube, record)? {
        Observed::Recorded(_) => Ok(()),
        Observed::Gone => {
            let instance = cube.instance(record.generation);
            runc::delete(cube, &instance)?;
            EndpointGroup::of(&instance).end()?;
            end_all(cube)?;
            close_all(cube.name())
        }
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
    let generation = Generation::new(latest_generation(cube, previous)?)
        .next()
        .ok_or_else(|| Failure::new(ErrorCode::Exhausted, "no more generations"))?;
    let record = Record {
        generation: generation.get(),
        instance: random_name()?,
        boot: boot()?,
        label: manifest.label,
        image: approval.digest().to_string(),
        signer: approval.signer().to_string(),
        identity: None,
        first_user,
        user: None,
        memory_mib: manifest.memory_mib + manifest.label.own_memory(),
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
        .map(|index| FIRST_CUBE_USER + index * CUBE_USERS)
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
