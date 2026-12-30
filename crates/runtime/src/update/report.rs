//! What became of updates, for people.

use std::fs;
use std::path::{Path, PathBuf};

use qf_service::{RUN, store, uptime};
use qf_types::Failure;
use serde::{Deserialize, Serialize};

use super::job::{Job, Phase, Target, all};
use super::window::window;

/// Nobody new was let in for this many seconds. A person should look at it.
pub(super) const URGENT: u64 = 10 * 60;

/// The latest news about one update. Lost with a restart of the server, the
/// audit is not.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct News {
    /// Name of the job.
    job: String,
    text: String,
    /// Whether it is over, and whether it was a success.
    success: Option<bool>,
}

/// An update that is not over.
#[derive(Debug, Clone)]
pub struct Pending {
    /// What is updated.
    pub target: Target,
    /// What it waits for.
    pub text: String,
    /// Whether it has begun. Nobody new is let in then.
    pub begun: bool,
    /// Whether that has been so for a long time.
    pub urgent: bool,
}

/// Notes what a job waits for.
pub(super) fn note(job: &Job, text: &str) {
    write(job, text, None);
}

/// Notes how a job has ended.
pub(super) fn conclude(job: &Job, result: &Result<String, Failure>) {
    match result {
        Ok(text) => write(job, text, Some(true)),
        Err(failure) => write(job, &failure.to_string(), Some(false)),
    }
}

/// Only for display, so a failure changes nothing.
fn write(job: &Job, text: &str, success: Option<bool>) {
    let news = News {
        job: job.name.clone(),
        text: text.to_owned(),
        success,
    };
    let path = path(&job.target);
    if read(&job.target).is_some_and(|old| (&old.job, &old.text) == (&news.job, &news.text)) {
        return;
    }
    if let Some(folder) = path.parent() {
        let _ = fs::create_dir_all(folder);
    }
    if let Ok(data) = serde_json::to_vec(&news) {
        let _ = store(&path, &data);
    }
}

fn read(target: &Target) -> Option<News> {
    serde_json::from_slice(&fs::read(path(target)).ok()?).ok()
}

/// How a job has ended, if it has.
pub(super) fn result(job: &Job) -> Option<(bool, String)> {
    let news = read(&job.target).filter(|news| news.job == job.name)?;
    Some((news.success?, news.text))
}

/// What a job waits for.
pub(super) fn state(job: &Job) -> Option<String> {
    let news = read(&job.target).filter(|news| news.job == job.name);
    news.map(|news| news.text)
}

/// All updates that are not over.
///
/// # Errors
///
/// Fails if that cannot be found out.
pub fn pending() -> Result<Vec<Pending>, Failure> {
    let now = uptime()?;
    let jobs = all()?.into_iter().map(|job| {
        let since = match job.phase {
            Phase::Waiting => None,
            Phase::Emptying(since) | Phase::Stopping(since) => Some(since),
            Phase::Finishing => Some(now),
        };
        Pending {
            text: state(&job).unwrap_or_else(|| "it is about to begin".to_owned()),
            begun: since.is_some(),
            urgent: since.is_some_and(|since| now.saturating_sub(since) >= URGENT),
            target: job.target,
        }
    });
    Ok(jobs.collect())
}

/// All of it as text.
///
/// # Errors
///
/// The same.
pub fn describe() -> Result<String, Failure> {
    let mut lines: Vec<String> = Vec::new();
    for one in pending()? {
        let (mark, name) = (
            if one.urgent {
                "URGENT    "
            } else {
                "Update    "
            },
            &one.target,
        );
        let text = one.text.replace('\n', "\n          ");
        lines.push(format!("{mark}{name}: {text}"));
        let whom = one.target.word();
        lines.push(format!("          Do not wait: qf update force {whom}"));
        lines.push(format!("          Break off:   qf update cancel {whom}"));
    }
    if lines.is_empty() {
        lines.push("no update is under way".to_owned());
    }
    lines.push(match window()? {
        None => "Window    none, updates begin at any time".to_owned(),
        Some(window) if window.ask => {
            format!("Window    {window}. At its end a person decides about the rest")
        }
        Some(window) => format!("Window    {window}. What has begun continues after its end"),
    });
    Ok(lines.join("\n"))
}

fn path(target: &Target) -> PathBuf {
    Path::new(RUN).join("updates").join(target.file())
}
