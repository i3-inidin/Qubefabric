//! Lets a person run a command in a running Cube, and keeps what it said.
//!
//! A process of its own accompanies the command, so that it goes on while nobody
//! waits for it. Each Cube runs one such command at a time.

use std::fs;
use std::io::{BufReader, Read, Write, stdout};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::sync_channel;
use std::thread::spawn;
use std::time::Duration;

use qf_types::{ErrorCode, Failure, OrFail, date, now, quoted};
use rustix::process::setsid;

use crate::cube::{Cube, Lock, create_private};
use crate::inside::{Finish, Tail, Visit};
use crate::log::Log;
use crate::quarantine::refuse_isolated;
use crate::record::Record;
use crate::status::{Observed, observe};

const WHAT: &str = "cannot run the command";
/// Longest time for one command, in seconds.
const LONGEST: u32 = 24 * 60 * 60;
/// Whoever has given the order gets the result if it comes this soon.
const PATIENCE: Duration = Duration::from_secs(8);
/// Most of the output that is in that answer. All of it is in the record.
const SHOWN: usize = 64 * 1024;

/// What a person wants to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wish {
    /// Program and arguments.
    pub words: Vec<String>,
    /// How long it may take, in seconds.
    pub seconds: u32,
}

impl Wish {
    /// Reads the words as a JSON list, and the time.
    ///
    /// # Errors
    ///
    /// `Invalid` if there are none or if the time makes no sense.
    pub fn parse(words: &[u8], seconds: &str) -> Result<Self, Failure> {
        let words: Vec<String> = serde_json::from_slice(words).or_fail(ErrorCode::Invalid, WHAT)?;
        let invalid = |text: &str| Failure::new(ErrorCode::Invalid, text);
        if words.first().is_none_or(String::is_empty) {
            return Err(invalid("please name a program"));
        }
        if words.iter().any(|word| word.contains('\0')) {
            return Err(invalid("a command contains no zero bytes"));
        }
        let seconds = seconds.parse().ok();
        let seconds = seconds.filter(|seconds| (1..=LONGEST).contains(seconds));
        let seconds = seconds.ok_or_else(|| {
            invalid(&format!(
                "a command may take between 1 and {LONGEST} seconds"
            ))
        })?;
        Ok(Self { words, seconds })
    }

    fn describe(&self) -> String {
        let words = self.words.iter().map(|word| quoted(word));
        words.collect::<Vec<_>>().join(" ")
    }
}

/// The present run, if its program is running.
fn present(cube: &Cube) -> Result<Record, Failure> {
    refuse_isolated(cube)?;
    let name = cube.name();
    let record = Record::load(cube)?;
    if let Some(record) = record
        && matches!(observe(cube, &record)?, Observed::Alive { .. })
    {
        return Ok(record);
    }
    let text = format!("cube {name} is not running, so nothing can be run in it");
    Err(Failure::new(ErrorCode::Conflict, text))
}

/// Describes running it.
///
/// # Errors
///
/// Fails if the Cube is not running, or if another command is.
pub fn preview_command(cube: &Cube, wish: &Wish) -> Result<String, Failure> {
    let record = present(cube)?;
    if cube.is_locked(Lock::Command) {
        return Err(busy(cube));
    }
    Ok(format!(
        "Run       {}\n\
         In        {}\n\
         Rights    those of its own program, with its variables and secrets\n\
         Time      {} s at most\n\
         Kept      what it says, with your name",
        wish.describe(),
        cube.instance(record.generation),
        wish.seconds
    ))
}

fn busy(cube: &Cube) -> Failure {
    let name = cube.name();
    let text = format!(
        "a command is running in cube {name} already. To end it: qf cube run {name} --cancel"
    );
    Failure::new(ErrorCode::Conflict, text)
}

/// Runs it for this person. If it is over soon, the answer is what it said.
///
/// # Errors
///
/// Fails if it could not be started.
pub fn order_command(cube: &Cube, by: &str, wish: &Wish) -> Result<String, Failure> {
    present(cube)?;
    let program = std::env::current_exe().or_fail(ErrorCode::Unavailable, WHAT)?;
    let mut child = Command::new(program)
        .args(["attend", cube.name().as_str(), by])
        .arg(wish.seconds.to_string())
        .current_dir("/")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .or_fail(ErrorCode::Unavailable, WHAT)?;
    if let Some(mut stdin) = child.stdin.take() {
        let words = serde_json::to_vec(&wish.words).or_fail(ErrorCode::Invalid, WHAT)?;
        // If it ends early, its answer tells why.
        let _ = stdin.write_all(&words);
    }
    let (done, answer) = sync_channel(1);
    let output = child.stdout.take();
    spawn(move || {
        let mut text = String::new();
        if let Some(output) = output {
            let _ = BufReader::new(output).read_to_string(&mut text);
        }
        let _ = done.send((text, child.wait().is_ok_and(|status| status.success())));
    });
    match answer.recv_timeout(PATIENCE) {
        Ok((text, true)) => Ok(text.trim_end().to_owned()),
        Ok((text, false)) if text.is_empty() => Err(Failure::new(ErrorCode::UnknownOutcome, WHAT)),
        Ok((text, false)) => Err(Failure::new(ErrorCode::Invalid, text.trim_end())),
        // It goes on without anybody waiting.
        Err(_) => Ok(format!(
            "it is still running. What it says: qf cube commands {}",
            cube.name()
        )),
    }
}

/// Accompanies a command until its end, in a process of its own. Writes what has
/// become of it to the output.
///
/// # Errors
///
/// Fails if it could not be started, or if nobody can see how it ended.
pub fn attend_command(cube: &Cube, by: &str, wish: &Wish) -> Result<(), Failure> {
    setsid().or_fail(ErrorCode::Unavailable, WHAT)?;
    let result = attend(cube, by, wish);
    let text = match &result {
        Ok(text) => text.clone(),
        Err(failure) => failure.to_string(),
    };
    // Perhaps nobody listens any more.
    let _ = writeln!(stdout(), "{text}");
    result.map(|_| ())
}

fn attend(cube: &Cube, by: &str, wish: &Wish) -> Result<String, Failure> {
    let record = present(cube)?;
    let _lock = cube.lock(Lock::Command).map_err(|_| busy(cube))?;
    let _ = fs::remove_file(cancel_mark(cube));
    let instance = cube.instance(record.generation);
    let what = "cannot record the command";
    let mut log = Log::resume(&cube.commands_file()).or_fail(ErrorCode::Unavailable, what)?;
    // Without a record, nothing is run.
    let first = format!(
        "--- {} UTC, {by} in {instance}: {} ---\n",
        date(now()),
        wish.describe()
    );
    log.write(first.as_bytes())
        .or_fail(ErrorCode::Unavailable, what)?;
    let visit = Visit {
        cube,
        instance: &instance,
        user: record.user,
        kind: "command",
        words: &wish.words,
        limit: Duration::from_secs(wish.seconds.into()),
    };
    let began = now();
    let sink = Both {
        log,
        tail: Tail::new(SHOWN),
        fresh: true,
    };
    let (finish, sink) = visit.run(sink, || cancel_mark(cube).exists())?;
    let end = match finish {
        Finish::Code(code) => format!("exit code {code}"),
        Finish::TooLong => format!("it was ended after {} s", wish.seconds),
        Finish::Cancelled => "a person has ended it".to_owned(),
    };
    let last = format!("{end}, after {} s", now().saturating_sub(began));
    let Some(mut sink) = sink else {
        return Ok(format!("{last}. Something it has started is still running"));
    };
    let line = if sink.fresh { "" } else { "\n" };
    let _ = sink.log.write(format!("{line}--- {last} ---\n").as_bytes());
    let said = sink.tail.text();
    Ok(if said.is_empty() {
        last
    } else {
        format!("{said}\n{last}")
    })
}

/// Writes into the record, and remembers the end for the answer.
struct Both {
    log: Log,
    tail: Tail,
    /// The next character begins a line.
    fresh: bool,
}

impl Write for Both {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        if let Some(last) = data.last() {
            self.fresh = *last == b'\n';
        }
        self.tail.write_all(data)?;
        self.log.write(data)?;
        Ok(data.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Describes ending the command that runs in a Cube.
///
/// # Errors
///
/// Fails if there is none.
pub fn preview_cancel_command(cube: &Cube) -> Result<String, Failure> {
    if !cube.is_locked(Lock::Command) {
        let text = format!("no command is running in cube {}", cube.name());
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    Ok(format!(
        "End       the command that is running in cube {}\n\
         Effect    it is asked to end, and after 5 s it is ended. The Cube keeps running",
        cube.name()
    ))
}

/// Ends it.
///
/// # Errors
///
/// Fails if there is none.
pub fn cancel_command(cube: &Cube) -> Result<String, Failure> {
    preview_cancel_command(cube)?;
    create_private(&cancel_mark(cube)).or_fail(ErrorCode::Unavailable, "cannot end it")?;
    Ok("the command is being ended".to_owned())
}

/// Whether a command is running in this Cube.
#[must_use]
pub fn has_command(cube: &Cube) -> bool {
    cube.exists() && cube.is_locked(Lock::Command)
}

fn cancel_mark(cube: &Cube) -> PathBuf {
    cube.commands_file().with_extension("cancel")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_has_a_program_and_an_end() {
        let wish = Wish::parse(br#"["ls", "-l", "/my files"]"#, "60").unwrap();
        assert_eq!(wish.words.len(), 3);
        for (words, seconds) in [
            ("[]", "60"),
            (r#"[""]"#, "60"),
            (r#"["a\u0000"]"#, "60"),
            ("ls", "60"),
            (r#"["ls"]"#, "0"),
            (r#"["ls"]"#, "86401"),
            (r#"["ls"]"#, "soon"),
        ] {
            assert!(Wish::parse(words.as_bytes(), seconds).is_err(), "{words}");
        }
    }
}
