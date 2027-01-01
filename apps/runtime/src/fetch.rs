//! Lets the program `qf-images` fetch an image, and watches over it.
//!
//! That takes minutes. So a process of its own does it, and everybody can see how
//! far it is. One image is fetched at a time.

use std::fs::{DirBuilder, File};
use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, chown};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::Duration;

use qf_runtime::Safe;
use qf_service::IMAGES;
use qf_supply::Reference;
use qf_types::{Digest, ErrorCode, Failure, Id, OrFail, now, printable};
use rustix::process::{Pid, Signal, kill_process_group};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::job::Job;
use crate::kms::Vault;
use crate::library;

const WHAT: &str = "cannot fetch the image";
const JOB: Job = Job {
    name: "image-fetch",
    what: "fetching an image",
};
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
struct State {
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
    let name = reference.to_string();
    JOB.begin(&["image-work", &name], order.to_string().as_bytes())?;
    Ok(format!("{reference} is being fetched"))
}

/// Ends the fetch that is under way.
pub fn cancel() -> Result<String, Failure> {
    JOB.cancel()?;
    Ok("the fetch is being ended".to_owned())
}

/// Says what ending it means.
pub fn preview_cancel() -> Result<String, Failure> {
    JOB.expect_running()?;
    let name = job().map_or_else(String::new, |job| job.name);
    Ok(format!(
        "End       the fetch of {name}\nEffect    what has arrived is thrown away"
    ))
}

/// Which fetch is meant.
pub fn revision() -> String {
    job().map_or_else(|| "none".to_owned(), |job| job.started.to_string())
}

/// The process that fetches one image. It ends with it.
pub fn work(name: &str, order: &[u8]) -> Result<(), Failure> {
    let _lock = JOB.enter()?;
    library::prepare()?;
    let mut job = State {
        name: name.to_owned(),
        started: now(),
        failure: None,
    };
    JOB.note(&job)?;
    JOB.started()?;
    let folder = library::place().join("work");
    let result = examine(&JOB, &folder, None, order).and_then(|()| library::take(&folder));
    let _ = library::clear(&folder);
    match result {
        Ok(_) => {
            JOB.forget();
            Ok(())
        }
        Err(failure) => {
            job.failure = Some(failure.to_string());
            JOB.note(&job)
        }
    }
}

/// Fetches an image as a part of other work, and waits for it.
pub fn obtain(
    job: &Job,
    reference: &Reference,
    account: Option<(String, String)>,
) -> Result<Digest, Failure> {
    let _lock = JOB.lock()?;
    library::prepare()?;
    let order = json!({
        "reference": reference.to_string(),
        "account": account,
        "offline": false,
    });
    let folder = library::place().join("work");
    let result = examine(job, &folder, None, order.to_string().as_bytes());
    let result = result.and_then(|()| library::take(&folder));
    let _ = library::clear(&folder);
    result
}

/// Runs `qf-images` without any rights, for this job. `mode` is a further word for it.
pub fn examine(job: &Job, folder: &Path, mode: Option<&str>, order: &[u8]) -> Result<(), Failure> {
    library::clear(folder)?;
    DirBuilder::new()
        .mode(0o700)
        .create(folder)
        .and_then(|()| chown(folder, Some(IMAGES), Some(IMAGES)))
        .or_fail(ErrorCode::Unavailable, WHAT)?;
    let program = std::env::current_exe().or_fail(ErrorCode::Unavailable, WHAT)?;
    let mut child = Command::new(program.with_file_name("qf-images"))
        .arg(folder)
        .args(mode)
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
        if !stopped && job.is_cancelled() {
            stopped = true;
            if let Some(group) = group {
                let _ = kill_process_group(group, Signal::KILL);
            }
        }
        sleep(PAUSE);
    };
    if stopped {
        return job.go_on();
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
    if JOB.is_running() {
        return Some(format!("fetching {}: {}", job.name, progress()));
    }
    Some(format!("{} was not fetched: {}", job.name, reason(&job)))
}

/// The same as data.
pub fn data() -> Value {
    let Some(job) = job() else {
        return Value::Null;
    };
    let running = JOB.is_running();
    let detail = if running { progress() } else { reason(&job) };
    json!({ "name": job.name, "started": job.started, "running": running, "detail": detail })
}

fn reason(job: &State) -> String {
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

fn job() -> Option<State> {
    JOB.read()
}
