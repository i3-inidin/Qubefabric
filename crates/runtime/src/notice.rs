//! Signs that a Cube does something that nobody expects of it.
//!
//! They prove nothing. A person, or what a person has decided before, judges them.

use std::collections::VecDeque;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use qf_service::{RUN, store};
use qf_types::{Id, now, printable};
use serde::{Deserialize, Serialize};

use crate::cube::Cube;
use crate::group::processes;
use crate::label::Label;
use crate::record::Record;

/// The program that prepares new processes in a Cube.
const HELPER: [&str; 2] = ["/usr/sbin/runc", "/usr/bin/runc"];
/// So many refused connections within a minute are no accident.
const MANY: usize = 30;
const MINUTE: u64 = 60;
/// Longest name of a program that is shown, in characters.
const LONGEST: usize = 200;

/// Something that was noticed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sign {
    /// Names it, so that the same thing is recognised again.
    pub key: String,
    /// What was seen.
    pub text: String,
}

/// Counts refused connections of one Cube.
#[derive(Default)]
pub(crate) struct Refusals {
    recent: VecDeque<u64>,
    told: bool,
}

impl Refusals {
    /// Another one. Tells others if there are too many.
    pub(crate) fn count(&mut self, service: &Id, now: u64) {
        self.recent.push_back(now);
        while self.recent.front().is_some_and(|at| at + MINUTE < now) {
            self.recent.pop_front();
            self.told = false;
        }
        if self.recent.len() >= MANY && !self.told {
            self.told = true;
            let file = file(service);
            if let Some(folder) = file.parent() {
                let _ = fs::create_dir_all(folder);
            }
            let _ = store(&file, now.to_string().as_bytes());
        }
    }
}

fn file(service: &Id) -> PathBuf {
    Path::new(RUN).join("noticed").join(service.as_str())
}

/// What is striking about a Cube at this moment.
#[must_use]
pub fn signs(cube: &Cube) -> Vec<Sign> {
    let mut signs = Vec::new();
    let refused = fs::read_to_string(file(cube.name()));
    if let Ok(at) = refused.unwrap_or_default().trim().parse::<u64>()
        && now().saturating_sub(at) < MINUTE
    {
        signs.push(Sign {
            key: "refused connections".to_owned(),
            text: format!("it tried {MANY} connections within a minute that are not permitted"),
        });
    }
    // With a kernel of its own, the server does not see what runs in a Cube.
    if let Ok(Some(record)) = Record::load(cube)
        && record.label == Label::L1
    {
        let programs = processes(&cube.instance(record.generation));
        for program in programs.into_iter().filter_map(foreign) {
            let text = format!("it runs a program that does not come from its image: {program}");
            let sign = Sign { key: program, text };
            if !signs.contains(&sign) {
                signs.push(sign);
            }
        }
    }
    signs
}

/// The program of this process, if its file does not lie where the files of the
/// image lie.
fn foreign(process: i32) -> Option<String> {
    let place = PathBuf::from(format!("/proc/{process}"));
    let program = fs::metadata(place.join("exe")).ok()?;
    let root = fs::metadata(place.join("root/")).ok()?;
    if program.dev() == root.dev() {
        return None;
    }
    // For a moment, every new process in a Cube still is the one that prepares it.
    let name = fs::read_to_string(place.join("comm")).unwrap_or_default();
    let is_it = |path| fs::metadata(path).is_ok_and(|helper| helper.len() == program.len());
    if name.starts_with("runc") && HELPER.iter().any(is_it) {
        return None;
    }
    let path = fs::read_link(place.join("exe")).ok()?;
    let path = path.to_string_lossy();
    let path = path.strip_suffix(" (deleted)").unwrap_or(&path);
    Some(
        printable(path)
            .replace('\n', " ")
            .chars()
            .take(LONGEST)
            .collect(),
    )
}
