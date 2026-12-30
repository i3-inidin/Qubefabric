//! The place of the logs.

use std::os::unix::fs::{MetadataExt, chown};
use std::path::{Path, PathBuf};

use qf_audit::{Entry, Journal, Step, Writer, location, move_to, probe};
use qf_runtime::{ENOUGH, Level, Logs, Room, halted, space};
use qf_service::{Service, claim};
use qf_types::{ErrorCode, Failure, OrFail, now};

/// Created in the folder that the administrator names.
const NAME: &str = "qubefabric-audit";

/// The audit, as the watch over the disk needs it.
pub struct Disk;

impl Logs for Disk {
    fn folder(&self) -> Result<PathBuf, Failure> {
        location()
    }

    fn probe(&self) -> Result<(), Failure> {
        probe()
    }

    fn record(&self, action: &str, detail: &str) {
        // If it cannot be written, that is the very reason for this message.
        let _ = Writer.record(Entry {
            actor: "server".to_owned(),
            action: action.to_owned(),
            target: "logs".to_owned(),
            order: String::new(),
            step: Step::Done,
            detail: detail.to_owned(),
        });
    }

    fn changed(&self, action: &str, target: &str, success: bool, detail: &str) {
        // The state of the server itself shows it as well.
        let _ = Writer.record(Entry {
            actor: "server".to_owned(),
            action: action.to_owned(),
            target: target.to_owned(),
            order: String::new(),
            step: if success { Step::Done } else { Step::Failed },
            detail: detail.to_owned(),
        });
    }
}

/// Lines about the logs, for the state of the server.
pub fn about() -> Vec<String> {
    let room = Room::of(&Disk, now());
    let mut lines = vec![match &room {
        Ok(room) => format!("Logs      {}, {}", room.folder.display(), room.describe()),
        Err(failure) => format!("Logs      {failure}"),
    }];
    let level = room.map_or(Level::Urgent, |room| room.level());
    if let Some(reason) = halted() {
        lines.push(format!(
            "HALTED    {reason}\n\
             \u{20}         No Cube runs until this is solved. Then they start by themselves"
        ));
    }
    let urgency = match level {
        Level::Fine => return lines,
        Level::Early => "WARNING   the disk with the logs fills up",
        Level::Urgent => "WARNING   ACT NOW. Once the logs cannot be written, all Cubes stop",
        Level::Full => "NEEDED    more room for the logs",
    };
    lines.push(format!(
        "{urgency}\n\
         \u{20}         Free some space on this disk, or move the logs to another one:\n\
         \u{20}         qf log move --to <folder>"
    ));
    lines
}

/// Changes when the logs were moved.
pub fn revision() -> Result<String, Failure> {
    Ok(location()?.display().to_string())
}

/// Says what moving the logs means.
pub fn preview(to: &str) -> Result<String, Failure> {
    let (from, target) = (location()?, target(to)?);
    let used = size(&from)?;
    has_room(to, used)?;
    let there = Path::new(to).metadata();
    let there = there.or_fail(ErrorCode::Invalid, "cannot look at the folder")?;
    let same = from.metadata().is_ok_and(|here| here.dev() == there.dev());
    let note = if same {
        "\nNote      this is the same disk as before. It gives the logs no more room"
    } else {
        ""
    };
    Ok(format!(
        "Move      the logs of this server, {} KiB\n\
         From      {}\n\
         To        {}\n\
         Effect    everything is copied and compared first. Then new entries go there\n\
         \u{20}         and the earlier files are deleted\n\
         Otherwise if anything fails, the logs stay where they are\n\
         Yours     this disk must be there whenever the server starts. Without it no\n\
         \u{20}         Cube runs{note}",
        used.div_ceil(1024),
        from.display(),
        target.display()
    ))
}

/// Moves the logs.
pub fn relocate(to: &str) -> Result<String, Failure> {
    let target = target(to)?;
    has_room(to, size(&location()?)?)?;
    let what = "cannot hand over the new folder";
    claim(&target)?;
    let user = Some(Service::Audit.user());
    chown(&target, user, user).or_fail(ErrorCode::Unavailable, what)?;
    let left = move_to(&target)?;
    let text = format!("the logs are now in {}", target.display());
    Ok(match left {
        None => text,
        Some(rest) => format!("{text}\nWARNING: the earlier files are still there, {rest}"),
    })
}

/// The logs only go where nobody but root can exchange their folder, and where
/// their service can reach it.
fn target(to: &str) -> Result<PathBuf, Failure> {
    let refuse = |text: String| Failure::new(ErrorCode::Invalid, text);
    let folder = Path::new(to);
    let real = folder.canonicalize();
    let real = real.or_fail(ErrorCode::Invalid, &format!("there is no folder {to}"))?;
    if !folder.is_absolute() || real != folder || !real.is_dir() {
        return Err(refuse(format!("{to} is not the full path of a folder")));
    }
    for part in real.ancestors() {
        let data = part.metadata();
        let data = data.or_fail(ErrorCode::Invalid, "cannot look at the folder")?;
        // Where anybody may write, the sticky bit protects the folders of others.
        let shared = data.mode() & 0o022 != 0 && data.mode() & 0o1000 == 0;
        if data.uid() != 0 || shared {
            let text = format!("others than root can change {}", part.display());
            return Err(refuse(text));
        }
        if data.mode() & 0o001 == 0 {
            let text = format!(
                "the service for the logs cannot reach {}. Allow it with: chmod o+x {0}",
                part.display()
            );
            return Err(refuse(text));
        }
    }
    let target = real.join(NAME);
    if target == location()? {
        let text = "the logs are there already";
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    Ok(target)
}

/// On a disk that is nearly full, all Cubes would stop at once.
fn has_room(to: &str, used: u64) -> Result<(), Failure> {
    let (free, _) = space(Path::new(to))?;
    let needed = used + ENOUGH;
    if free >= needed {
        return Ok(());
    }
    let mib = |bytes: u64| bytes.div_ceil(1024 * 1024);
    let text = format!(
        "the disk with {to} has too little room: {} MiB are free, the logs need {} MiB",
        mib(free),
        mib(needed)
    );
    Err(Failure::new(ErrorCode::Exhausted, text))
}

fn size(folder: &Path) -> Result<u64, Failure> {
    let what = "cannot look at the logs";
    let mut size = 0;
    for entry in folder.read_dir().or_fail(ErrorCode::Unavailable, what)? {
        let data = entry.and_then(|entry| entry.metadata());
        size += data.or_fail(ErrorCode::Unavailable, what)?.len();
    }
    Ok(size)
}
