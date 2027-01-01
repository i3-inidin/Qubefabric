//! Finds what has not been sent yet.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{ErrorKind, Read, Seek, SeekFrom};
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use qf_audit::{Line, after};
use qf_runtime::{Cube, output_files};
use qf_types::{ErrorCode, Failure, OrFail, now};
use serde::{Deserialize, Serialize};

use super::file;
use super::target::Target;
use crate::care::{load, save};

const WHAT: &str = "cannot read the output";
/// Most bytes of one Cube in one message.
const PART: u64 = 256 * 1024;

/// What was sent already.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub(super) struct Places {
    /// Number of the latest entry of the audit.
    pub(super) audit: u64,
    /// For each Cube the number of a file, and a place in it.
    cubes: BTreeMap<String, (u64, u64)>,
}

/// What a Cube has written.
pub(super) struct Output {
    pub(super) cube: String,
    pub(super) text: String,
}

/// What goes out together.
#[derive(Default)]
pub(super) struct Batch {
    pub(super) audit: Vec<Line>,
    pub(super) outputs: Vec<Output>,
    /// When it was collected. Cubes do not note when they have written something.
    pub(super) time: u64,
}

impl Places {
    pub(super) fn load() -> Result<Self, Failure> {
        Ok(load(&file("places.json"))?.unwrap_or_default())
    }

    pub(super) fn save(&self) -> Result<(), Failure> {
        save(&file("places.json"), self)
    }
}

impl Batch {
    pub(super) fn is_empty(&self) -> bool {
        self.audit.is_empty() && self.outputs.is_empty()
    }

    /// Number of entries and lines.
    pub(super) fn len(&self) -> usize {
        let lines = self.outputs.iter().map(|one| one.text.lines().count());
        self.audit.len() + lines.sum::<usize>()
    }

    /// Something to try whether it arrives.
    pub(super) fn test() -> Self {
        let output = Output {
            cube: "test".to_owned(),
            text: "This is a test. Everything arrives as it should.".to_owned(),
        };
        Self {
            outputs: vec![output],
            time: now(),
            ..Self::default()
        }
    }
}

/// The next part that the other side does not have yet. `places` says afterwards how
/// far that goes.
pub(super) fn next(target: &Target, places: &mut Places) -> Result<Batch, Failure> {
    let mut batch = Batch {
        time: now(),
        ..Batch::default()
    };
    if target.audit {
        batch.audit = after(places.audit)?;
        if let Some(line) = batch.audit.last() {
            places.audit = line.number;
        }
    }
    if target.output {
        let cubes = Cube::all()?;
        places
            .cubes
            .retain(|name, _| cubes.iter().any(|cube| cube.name().as_str() == name));
        for cube in cubes {
            let name = cube.name().to_string();
            let before = places.cubes.get(&name).copied();
            let (text, place) = read(&output_files(&cube), before)?;
            if let Some(place) = place {
                places.cubes.insert(name.clone(), place);
            }
            if !text.is_empty() {
                batch.outputs.push(Output { cube: name, text });
            }
        }
    }
    Ok(batch)
}

/// Goes on after this place. The previous file is read to its end first.
fn read(
    files: &[impl AsRef<Path>],
    before: Option<(u64, u64)>,
) -> Result<(String, Option<(u64, u64)>), Failure> {
    let mut known = Vec::new();
    for path in files {
        match File::open(path) {
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            file => {
                let file = file.or_fail(ErrorCode::Unavailable, WHAT)?;
                let data = file.metadata().or_fail(ErrorCode::Unavailable, WHAT)?;
                known.push((file, data.ino(), data.len()));
            }
        }
    }
    // Whatever is older than the noted file was sent.
    let first = known
        .iter()
        .position(|(_, number, _)| before.is_some_and(|(noted, _)| noted == *number));
    let (mut place, last) = (before, known.len().saturating_sub(1));
    for (index, (file, number, length)) in known.iter_mut().enumerate() {
        if first.is_some_and(|first| index < first) {
            continue;
        }
        let start = match before {
            // A new run may have emptied it.
            Some((noted, start)) if noted == *number && start <= *length => start,
            _ => 0,
        };
        let text = part(file, start)?;
        // Half a line is sent once the rest of it is there. In a file that was
        // replaced, there will be no rest.
        let whole = text
            .iter()
            .rposition(|&byte| byte == b'\n')
            .map(|at| at + 1);
        let whole = match whole {
            Some(whole) => whole,
            None if text.len() as u64 == PART || index < last => text.len(),
            None => 0,
        };
        place = Some((*number, start + whole as u64));
        if whole > 0 {
            let text = String::from_utf8_lossy(&text[..whole]).into_owned();
            return Ok((text, place));
        }
        // Nothing new in this one, so the next one may have something.
    }
    Ok((String::new(), place))
}

fn part(file: &mut File, start: u64) -> Result<Vec<u8>, Failure> {
    let mut data = Vec::new();
    file.seek(SeekFrom::Start(start))
        .and_then(|_| file.take(PART).read_to_end(&mut data))
        .or_fail(ErrorCode::Unavailable, WHAT)?;
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Write;

    #[test]
    fn output_is_read_once_across_files() {
        let name = format!("qf-output-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir(&folder).unwrap();
        let files = [folder.join("previous"), folder.join("present")];
        let add = |index: usize, text: &str| {
            let mut options = fs::OpenOptions::new();
            let mut file = options
                .create(true)
                .append(true)
                .open(&files[index])
                .unwrap();
            file.write_all(text.as_bytes()).unwrap();
        };
        let mut place = None;
        let mut next = || {
            let (text, then) = read(&files, place).unwrap();
            place = then;
            text
        };
        assert_eq!(next(), "");
        add(1, "one\ntwo\nhal");
        assert_eq!(next(), "one\ntwo\n");
        assert_eq!(next(), "");
        add(1, "f\nthree\n");
        // The file has become too large.
        fs::rename(&files[1], &files[0]).unwrap();
        add(1, "four\n");
        assert_eq!(next(), "half\nthree\n");
        assert_eq!(next(), "four\n");
        assert_eq!(next(), "");
        add(1, "five\n");
        assert_eq!(next(), "five\n");
        fs::remove_dir_all(&folder).unwrap();
    }
}
