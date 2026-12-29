//! Talks to the person at the terminal.

use std::io::{BufRead, Write, stderr, stdin, stdout};

use qf_types::{ErrorCode, Failure, OrFail};
use rustix::termios::{LocalModes, OptionalActions, isatty, tcgetattr, tcsetattr};

const WHAT: &str = "cannot read from the terminal";

/// Prints a text. Characters that could control the terminal are replaced:
/// parts of the text may come from a manifest or an image.
pub fn say(text: &str) -> Result<(), Failure> {
    writeln!(stdout(), "{}", clean(text)).or_fail(ErrorCode::Unavailable, "cannot write")
}

/// Prints a warning or an error.
pub fn warn(text: &str) {
    let _ = writeln!(stderr(), "{}", clean(text));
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

fn clean(text: &str) -> String {
    let safe = |c: char| {
        if c.is_control() && c != '\n' {
            '\u{fffd}'
        } else {
            c
        }
    };
    text.chars().map(safe).collect()
}

#[cfg(test)]
mod tests {
    use super::clean;

    #[test]
    fn a_text_cannot_control_the_terminal() {
        assert_eq!(clean("a\u{1b}[2Jb\r\nc"), "a\u{fffd}[2Jb\u{fffd}\nc");
    }
}
