//! `qf-setup` installs Qubefabric on a server and removes it again.
//!
//! Both show first what they would do and wait for a decision. Nothing on the
//! server that does not belong to Qubefabric is changed: no package, no user,
//! no setting.

mod install;
mod mounts;
mod origin;
mod place;
mod remove;
mod start_over;
mod system;
mod update;
mod version;

use std::io::{Write, stdin, stdout};
use std::path::Path;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};

use qf_types::{ErrorCode, Failure, OrFail};

const HELP: &str = "\
Qubefabric prototype. Not released for operation, do not use real data.

  qf-setup install <account> <public key> [--without-chip]
        install Qubefabric with this person as the first administrator
  qf-setup start-over <account> <public key>
        forget all accounts and trusted keys, for example after a lost key.
        This person becomes the only administrator. Cubes keep running
  qf-setup update
        replace the installed version by the one in the folder of this program.
        Call the new qf-setup for that, not the installed one. Cubes keep running
  qf-setup back
        return to the version before
  qf-setup origin <folder> <branch>
        remember where the source code lies, so that Qubefabric can be updated in
        its web interface. The folder is the one that install.sh has made
  qf-setup remove
        end all Cubes and remove Qubefabric with all its data

The person creates their key first, without root rights: qf account key <file>
With --yes at the end, update and back do not ask.";

/// Whether the person has agreed already.
static AGREED: AtomicBool = AtomicBool::new(false);

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect();
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let result = match words.as_slice() {
        ["install", name, key] => install::install(name, Path::new(key), true),
        ["install", name, key, "--without-chip"] => install::install(name, Path::new(key), false),
        ["start-over", name, key] => start_over::start_over(name, Path::new(key)),
        ["update", yes @ ..] if agreed(yes) => update::update(),
        ["back", yes @ ..] if agreed(yes) => update::back(),
        ["origin", folder, branch] => origin::remember(Path::new(folder), branch),
        ["remove"] => remove::remove(),
        _ => {
            let _ = writeln!(std::io::stderr(), "{HELP}");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            let _ = writeln!(std::io::stderr(), "qf-setup: {failure}");
            ExitCode::FAILURE
        }
    }
}

/// Remembers a `--yes`. Anything else is a mistake.
fn agreed(words: &[&str]) -> bool {
    AGREED.store(words == ["--yes"], Ordering::Relaxed);
    words.is_empty() || words == ["--yes"]
}

/// Shows a text and asks for a decision. Only the full word counts.
fn confirm(text: &str) -> Result<(), Failure> {
    if AGREED.load(Ordering::Relaxed) {
        say(text);
        return Ok(());
    }
    let mut output = stdout();
    write!(output, "{text}\n\nCarry this out? Type yes: ")
        .and_then(|()| output.flush())
        .or_fail(ErrorCode::Unavailable, "cannot write")?;
    let mut answer = String::new();
    let read = stdin().read_line(&mut answer);
    read.or_fail(ErrorCode::Unavailable, "cannot read")?;
    if answer.trim() == "yes" {
        return Ok(());
    }
    Err(Failure::new(ErrorCode::Denied, "nothing was changed"))
}

fn say(text: &str) {
    let _ = writeln!(stdout(), "{text}");
}
