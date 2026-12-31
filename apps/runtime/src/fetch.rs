//! Lets the program `qf-images` fetch an image, and watches over it.
//!
//! That takes minutes. So a process of its own does it, and everybody can see how
//! far it is. One image is fetched at a time.

use std::fs::{self, DirBuilder, File, TryLockError};
use std::io::{BufRead, BufReader, Read, Write, stdout};
use std::os::unix::fs::{DirBuilderExt, chown};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::Duration;

use qf_runtime::Safe;
use qf_service::{IMAGES, RUN, store};
use qf_supply::Reference;
use qf_types::{ErrorCode, Failure, Id, OrFail, now, printable};
use rustix::process::{Pid, Signal, kill_process_group, setsid};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::kms::Vault;
use crate::library;

const WHAT: &str = "cannot fetch the image";
const STARTED: &str = "started";
const PAUSE: Duration = Duration::from_millis(300);
/// Longest message that is shown.
const LONGEST: usize = 2000;

/// What comes with the order.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct How {
    /// Name at the registry, empty if it does not ask for one.
    account: String,
    /// The secret with its password.
    secret: String,
    /// Do not ask for known weaknesses.
    offline: bool,
}

/// What is known about the latest fetch.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Job {
    name: String,
    started: u64,
    failure: Option<String>,
}

/// Says what fetching an image means.
pub fn preview(name: &str, how: &[u8]) -> Result<String, Failure> {
    let reference = Reference::parse(name)?;
    let how = parse(how)?;
    password(&how)?;
    let account = if how.account.is_empty() {
        "none, the image must be public".to_owned()
    } else {
        format!(
            "{}, with the secret {}. {} gets both",
            how.account, how.secret, reference.registry
        )
    };
    let asks = if how.offline {
        "nobody is asked for known weaknesses"
    } else {
        "osv.dev is asked for known weaknesses. It gets names and versions of packages"
    };
    Ok(format!(
        "Fetch     {reference}\n\
         Account   {account}\n\
         Looks at  its packages, {asks}\n\
         Effect    nothing runs before somebody has accepted the image"
    ))
}

/// Begins to fetch an image and does not wait for the end.
pub fn begin(name: &str, how: &[u8]) -> Result<String, Failure> {
    let reference = Reference::parse(name)?;
    let how = parse(how)?;
    let account = password(&how)?.map(|password| (how.account, password));
    let order = json!({
        "reference": reference.to_string(),
        "account": account,
        "offline": how.offline,
    });
    let program = std::env::current_exe().or_fail(ErrorCode::Unavailable, WHAT)?;
    let mut child = Command::new(program)
        .args(["image-work", &reference.to_string()])
        .current_dir("/")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .or_fail(ErrorCode::Unavailable, WHAT)?;
    if let Some(mut stdin) = child.stdin.take() {
        // If it ends early, its answer tells why.
        let _ = stdin.write_all(order.to_string().as_bytes());
    }
    let mut answer = String::new();
    if let Some(output) = child.stdout.take() {
        let read = BufReader::new(output).read_line(&mut answer);
        read.or_fail(ErrorCode::UnknownOutcome, WHAT)?;
    }
    match answer.trim() {
        STARTED => Ok(format!("{reference} is being fetched")),
        "" => Err(Failure::new(ErrorCode::UnknownOutcome, WHAT)),
        reason => Err(Failure::new(ErrorCode::Conflict, reason)),
    }
}

/// Ends the fetch that is under way.
pub fn cancel() -> Result<String, Failure> {
    if !is_running() {
        let text = "no image is being fetched";
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    File::create(stop_mark()).or_fail(ErrorCode::Unavailable, "cannot end the fetch")?;
    Ok("the fetch is being ended".to_owned())
}

/// Says what ending it means.
pub fn preview_cancel() -> Result<String, Failure> {
    let job = job().filter(|_| is_running()).ok_or_else(|| {
        let text = "no image is being fetched";
        Failure::new(ErrorCode::Conflict, text)
    })?;
    Ok(format!(
        "End       the fetch of {}\nEffect    what has arrived is thrown away",
        job.name
    ))
}

/// Which fetch is meant.
pub fn revision() -> String {
    job().map_or_else(|| "none".to_owned(), |job| job.started.to_string())
}

/// The process that fetches one image. It ends with it.
pub fn work(name: &str, order: &[u8]) -> Result<(), Failure> {
    let _lock = match lock() {
        Ok(lock) => lock,
        Err(failure) => {
            let _ = writeln!(stdout(), "{failure}");
            return Err(failure);
        }
    };
    setsid().or_fail(ErrorCode::Unavailable, WHAT)?;
    let mut job = Job {
        name: name.to_owned(),
        started: now(),
        failure: None,
    };
    let _ = fs::remove_file(stop_mark());
    note(&job)?;
    writeln!(stdout(), "{STARTED}").or_fail(ErrorCode::Unavailable, WHAT)?;
    let folder = library::place().join("work");
    let result = examine(&folder, order).and_then(|()| library::take(&folder));
    let _ = library::clear(&folder);
    match result {
        Ok(_) => {
            let _ = fs::remove_file(job_file());
            Ok(())
        }
        Err(failure) => {
            job.failure = Some(failure.to_string());
            note(&job)
        }
    }
}

/// Runs `qf-images` without any rights.
fn examine(folder: &Path, order: &[u8]) -> Result<(), Failure> {
    library::clear(folder)?;
    DirBuilder::new()
        .mode(0o700)
        .create(folder)
        .and_then(|()| chown(folder, Some(IMAGES), Some(IMAGES)))
        .or_fail(ErrorCode::Unavailable, WHAT)?;
    let program = std::env::current_exe().or_fail(ErrorCode::Unavailable, WHAT)?;
    let mut child = Command::new(program.with_file_name("qf-images"))
        .arg(folder)
        .env_clear()
        .current_dir("/")
        // Also takes away all further groups.
        .uid(IMAGES)
        .gid(IMAGES)
        // Together with the programs it calls.
        .process_group(0)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .or_fail(ErrorCode::Unavailable, "cannot start qf-images")?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(order);
    }
    let group = i32::try_from(child.id()).ok().and_then(Pid::from_raw);
    let mut stopped = false;
    let status = loop {
        if let Some(status) = child.try_wait().or_fail(ErrorCode::Unavailable, WHAT)? {
            break status;
        }
        if !stopped && stop_mark().exists() {
            stopped = true;
            if let Some(group) = group {
                let _ = kill_process_group(group, Signal::KILL);
            }
        }
        sleep(PAUSE);
    };
    if stopped {
        return Err(Failure::new(
            ErrorCode::Conflict,
            "it was ended by a person",
        ));
    }
    if status.success() {
        return Ok(());
    }
    let mut reason = String::new();
    if let Some(stderr) = child.stderr.take() {
        let _ = stderr.take(LONGEST as u64).read_to_string(&mut reason);
    }
    let reason = match reason.trim() {
        "" => "qf-images ended without a reason",
        reason => reason,
    };
    Err(Failure::new(ErrorCode::Unavailable, printable(reason)))
}

/// What is being fetched, or why the latest one failed, for people.
pub fn about() -> Option<String> {
    let job = job()?;
    if is_running() {
        return Some(format!("fetching {}: {}", job.name, progress()));
    }
    Some(format!("{} was not fetched: {}", job.name, reason(&job)))
}

/// The same as data.
pub fn data() -> Value {
    let Some(job) = job() else {
        return Value::Null;
    };
    let running = is_running();
    let detail = if running { progress() } else { reason(&job) };
    json!({ "name": job.name, "started": job.started, "running": running, "detail": detail })
}

fn reason(job: &Job) -> String {
    let interrupted = || "it was interrupted, please try again".to_owned();
    job.failure.clone().unwrap_or_else(interrupted)
}

/// It is written by the program without rights.
fn progress() -> String {
    let path = library::place().join("work/progress");
    let regular = path.symlink_metadata().is_ok_and(|data| data.is_file());
    let mut text = String::new();
    if regular && let Ok(file) = File::open(path) {
        let _ = file.take(200).read_to_string(&mut text);
    }
    printable(&text)
}

fn password(how: &How) -> Result<Option<String>, Failure> {
    if how.account.is_empty() {
        return Ok(None);
    }
    let secret = Id::parse(&how.secret).or_fail(ErrorCode::Invalid, "secret with the password")?;
    Vault.secret(&secret).map(Some)
}

fn parse(how: &[u8]) -> Result<How, Failure> {
    serde_json::from_slice(how).or_fail(ErrorCode::Invalid, "order")
}

fn job() -> Option<Job> {
    serde_json::from_slice(&fs::read(job_file()).ok()?).ok()
}

fn note(job: &Job) -> Result<(), Failure> {
    let data = serde_json::to_vec(job).or_fail(ErrorCode::Invalid, WHAT)?;
    store(&job_file(), &data).or_fail(ErrorCode::Unavailable, WHAT)
}

/// Whoever holds this lock fetches an image.
fn lock() -> Result<File, Failure> {
    let place = library::place();
    let mut folder = DirBuilder::new();
    folder
        .recursive(true)
        .mode(0o711)
        .create(&place)
        .and_then(|()| {
            DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(place.join("stock"))
        })
        .or_fail(ErrorCode::Unavailable, WHAT)?;
    let file = File::create(lock_file()).or_fail(ErrorCode::Unavailable, WHAT)?;
    // Somebody may just be looking whether it is held.
    for _ in 0..10 {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::WouldBlock) => sleep(PAUSE / 10),
            Err(TryLockError::Error(error)) => {
                return Err(error).or_fail(ErrorCode::Unavailable, WHAT);
            }
        }
    }
    let text = "another image is being fetched, please wait for it";
    Err(Failure::new(ErrorCode::Conflict, text))
}

fn is_running() -> bool {
    File::open(lock_file())
        .is_ok_and(|file| matches!(file.try_lock_shared(), Err(TryLockError::WouldBlock)))
}

fn lock_file() -> PathBuf {
    Path::new(RUN).join("image-fetch.lock")
}

fn job_file() -> PathBuf {
    Path::new(RUN).join("image-fetch.json")
}

fn stop_mark() -> PathBuf {
    Path::new(RUN).join("image-fetch.stop")
}
