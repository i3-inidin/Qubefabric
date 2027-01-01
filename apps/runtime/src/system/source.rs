//! Newer versions of Qubefabric itself, built on this server from its source code.
//!
//! The folder with the source code belongs to whoever has installed Qubefabric, and
//! git and the compiler run with their rights, as they did then.

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use qf_types::{ErrorCode, Failure, OrFail};
use serde::{Deserialize, Serialize};

use super::follow::{Progress, answer, program};
use super::packages;
use super::plan::place;
use crate::care::load;

/// The state of the source code that this program was built from, if that is known.
pub const COMMIT: Option<&str> = option_env!("QF_COMMIT");
const PROGRAMS: &str = "/opt/qubefabric-prototype";
/// So many changes are fetched with the newest state.
const DEPTH: &str = "50";

/// Where the source code comes from. Written by `qf-setup origin`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Origin {
    /// Folder with the source code and the tools for building.
    folder: PathBuf,
    /// Branch in the repository.
    pub branch: String,
}

/// A newer state of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Newer {
    /// Its name.
    pub commit: String,
    /// When it was made.
    pub date: String,
    /// What is new, one line for each change.
    pub changes: Vec<String>,
}

impl Origin {
    /// `None` if Qubefabric was installed in another way.
    pub fn load() -> Result<Option<Self>, Failure> {
        load(&place().join("origin.json"))
    }

    pub fn expect() -> Result<Self, Failure> {
        Self::load()?.ok_or_else(|| {
            let text = "nobody knows where the source code of Qubefabric lies. It was not \
                        installed with install.sh, or that was long ago. Call install.sh once more";
            Failure::new(ErrorCode::Conflict, text)
        })
    }

    fn source(&self) -> PathBuf {
        self.folder.join("source")
    }

    /// A program with the rights of whoever owns the folder.
    fn command(&self, path: &str) -> Result<Command, Failure> {
        let source = self.source();
        let owner = fs::metadata(&source).or_fail(ErrorCode::Unavailable, "source code")?;
        let mut command = program(path);
        command
            .uid(owner.uid())
            .gid(owner.gid())
            .env("HOME", &self.folder)
            .current_dir(source);
        Ok(command)
    }

    fn git(&self, words: &[&str]) -> Result<Command, Failure> {
        let mut command = self.command("/usr/bin/git")?;
        // Nobody can answer a question, and nobody waits for a dead connection.
        command
            .env("GIT_TERMINAL_PROMPT", "0")
            .args([
                "-c",
                "http.lowSpeedLimit=1000",
                "-c",
                "http.lowSpeedTime=60",
            ])
            .args(words);
        Ok(command)
    }

    /// Looks for a newer state than the one in use.
    pub fn look(&self) -> Result<Option<Newer>, Failure> {
        let fetch = ["fetch", "-q", "--depth", DEPTH, "origin", &self.branch];
        answer(self.git(&fetch)?)?;
        let commit = answer(self.git(&["rev-parse", "FETCH_HEAD"])?)?;
        if COMMIT == Some(commit.as_str()) {
            return Ok(None);
        }
        let known = COMMIT.filter(|present| {
            let there = self.git(&["cat-file", "-e", present]);
            there.and_then(answer).is_ok()
        });
        let range = known.map_or_else(|| commit.clone(), |present| format!("{present}..{commit}"));
        let count = if known.is_some() { "50" } else { "5" };
        let words = ["log", "-n", count, "--no-merges", "--format=%s", &range];
        let changes = answer(self.git(&words)?)?;
        let date = answer(self.git(&["show", "-s", "--format=%cs", &commit])?)?;
        Ok(Some(Newer {
            commit,
            date,
            changes: changes.lines().map(str::to_owned).collect(),
        }))
    }

    /// Builds this state and uses it. Nothing changes if that does not work.
    pub fn renew(&self, commit: &str, progress: &mut Progress) -> Result<(), Failure> {
        let source = self.source();
        if !answer(self.git(&["status", "--porcelain"])?)?.is_empty() {
            let text = format!(
                "somebody has changed files in {}. Please move them away first",
                source.display()
            );
            return Err(Failure::new(ErrorCode::Conflict, text));
        }
        answer(self.git(&["reset", "-q", "--hard", commit])?)?;
        progress.say("installing packages it needs")?;
        packages::add(&needed(&source)?, progress)?;
        progress.say("building it")?;
        // The Cubes come first.
        let mut build = self.command("/usr/bin/nice")?;
        let jobs = jobs().to_string();
        build
            .env("RUSTUP_HOME", self.folder.join("tools/rustup"))
            .env("CARGO_HOME", self.folder.join("tools/cargo"))
            .env("QF_COMMIT", commit)
            .args([
                "-n",
                "15",
                "/usr/bin/cargo",
                "build",
                "--workspace",
                "--release",
            ])
            .args(["--locked", "--jobs", &jobs]);
        progress.follow(build, true, |line| {
            line.trim_start().starts_with("Compiling")
        })?;
        progress.say("exchanging the programs")?;
        let new = source.join("target/release/qf-setup");
        let mut exchange = program(&new.to_string_lossy());
        exchange.args(["update", "--yes"]);
        progress.follow(exchange, false, |_| false)
    }
}

/// Returns to the version before.
pub fn back(progress: &mut Progress) -> Result<(), Failure> {
    progress.say("exchanging the programs")?;
    let mut exchange = program(&format!("{PROGRAMS}/current/qf-setup"));
    exchange.args(["back", "--yes"]);
    progress.follow(exchange, false, |_| false)
}

/// Name of the version before, if there is one to return to.
pub fn previous() -> Option<String> {
    let link = |name| fs::read_link(Path::new(PROGRAMS).join(name)).ok();
    let before = link("previous").filter(|before| Some(before) != link("current").as_ref())?;
    Some(before.file_name()?.to_string_lossy().into_owned())
}

/// Packages of the system that this state of the source code names.
fn needed(source: &Path) -> Result<Vec<String>, Failure> {
    let what = "cannot find out which packages are needed";
    let script = fs::read_to_string(source.join("install.sh"));
    let script = script.or_fail(ErrorCode::Invalid, what)?;
    Ok(read_needed(&script))
}

fn read_needed(script: &str) -> Vec<String> {
    let line = script
        .lines()
        .find_map(|line| line.strip_prefix("packages="));
    let words = line
        .unwrap_or_default()
        .trim_matches('"')
        .split_whitespace();
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"+.-".contains(&byte);
    words
        .filter(|word| !word.starts_with('-') && word.bytes().all(plain))
        .map(str::to_owned)
        .collect()
}

/// One compiler needs about 1 GB.
fn jobs() -> usize {
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    let memory = fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let total = memory.lines().find_map(|line| {
        let number = line.strip_prefix("MemTotal:")?.trim().strip_suffix(" kB")?;
        number.parse::<usize>().ok()
    });
    (total.unwrap_or(0) / 1_000_000).clamp(1, cores)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packages_are_read_from_the_script() {
        let script = "#!/bin/sh\npackages=\"git runc -oX=1 a;b e2fsprogs\"\n";
        assert_eq!(read_needed(script), ["git", "runc", "e2fsprogs"]);
        assert!(read_needed("").is_empty());
    }
}
