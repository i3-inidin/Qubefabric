//! Talks to the person at the terminal.

use std::io::{BufRead, Write, stderr, stdin, stdout};

use qf_types::{ErrorCode, Failure, OrFail, printable};
use rustix::termios::{LocalModes, OptionalActions, isatty, tcgetattr, tcsetattr};

const WHAT: &str = "cannot read from the terminal";

/// Prints a text. Characters that could control the terminal are replaced:
/// parts of the text may come from a manifest or an image.
pub fn say(text: &str) -> Result<(), Failure> {
    writeln!(stdout(), "{}", printable(text)).or_fail(ErrorCode::Unavailable, "cannot write")
}

/// Prints a warning or an error.
pub fn warn(text: &str) {
    let _ = writeln!(stderr(), "{}", printable(text));
}

/// Asks for a decision. Only the full word counts.
pub fn confirm(question: &str) -> Result<bool, Failure> {
    ask(question)?;
    Ok(line()?.trim() == "yes")
}

/// Asks for a secret without showing it.
pub fn secret(question: &str) -> Result<String, Failure> {
    ask(question)?;
    let input = stdin();
    if !isatty(&input) {
        return line();
    }
    let before = tcgetattr(&input).or_fail(ErrorCode::Unavailable, WHAT)?;
    let mut hidden = before.clone();
    hidden.local_modes.remove(LocalModes::ECHO);
    hidden.local_modes.insert(LocalModes::ECHONL);
    tcsetattr(&input, OptionalActions::Flush, &hidden).or_fail(ErrorCode::Unavailable, WHAT)?;
    let answer = line();
    let restored = tcsetattr(&input, OptionalActions::Now, &before);
    restored.or_fail(ErrorCode::Unavailable, WHAT)?;
    answer
}

fn ask(question: &str) -> Result<(), Failure> {
    let mut output = stderr();
    write!(output, "{question}")
        .and_then(|()| output.flush())
        .or_fail(ErrorCode::Unavailable, "cannot write")
}

fn line() -> Result<String, Failure> {
    let mut line = String::new();
    let count = stdin().lock().read_line(&mut line);
    if count.or_fail(ErrorCode::Unavailable, WHAT)? == 0 {
        return Err(Failure::new(ErrorCode::Invalid, "no answer was given"));
    }
    line.truncate(line.trim_end_matches(['\r', '\n']).len());
    Ok(line)
}
