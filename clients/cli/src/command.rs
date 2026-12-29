//! Reads the command and decides what to answer.

use qf_types::Id;

const HELP: &str = "\
Qubefabric prototype. Not released for operation, do not use real data.

Usage:
  qf version              show the version
  qf cube start <name>    start a Cube        (not available yet)
  qf cube status <name>   show its real state (not available yet)
  qf cube stop <name>     stop it in order    (not available yet)";

/// Exit code of the process. Scripts may rely on these numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Exit {
    /// The command did what it says.
    Success = 0,
    /// The command was not understood. Nothing happened.
    Usage = 2,
    /// The function does not exist yet. Nothing happened.
    NotAvailable = 3,
}

/// What the process prints and how it ends.
#[derive(Debug, PartialEq, Eq)]
pub struct Answer {
    /// Text for the user.
    pub text: String,
    /// Exit code of the process.
    pub exit: Exit,
}

/// Decides the answer for the arguments after the program name.
pub fn answer(arguments: &[String]) -> Answer {
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    match words.as_slice() {
        [] | ["help" | "--help" | "-h"] => success(HELP),
        ["version" | "--version"] => success(concat!(
            "qf ",
            env!("CARGO_PKG_VERSION"),
            " (prototype, not released for operation)"
        )),
        ["cube", action @ ("start" | "status" | "stop"), name] => cube(action, name),
        _ => usage("unknown command, see: qf help"),
    }
}

fn cube(action: &str, name: &str) -> Answer {
    match Id::parse(name) {
        Err(reason) => usage(&format!("invalid Cube name: {reason}")),
        // An honest refusal: nothing is started and no state is invented.
        Ok(name) => Answer {
            text: format!("cube {action} {name}: not available yet"),
            exit: Exit::NotAvailable,
        },
    }
}

fn success(text: &str) -> Answer {
    Answer {
        text: text.to_owned(),
        exit: Exit::Success,
    }
}

fn usage(text: &str) -> Answer {
    Answer {
        text: text.to_owned(),
        exit: Exit::Usage,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(line: &str) -> Answer {
        let words: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
        answer(&words)
    }

    #[test]
    fn help_and_version_name_the_prototype() {
        for line in ["", "help", "--help", "version", "--version"] {
            let answer = run(line);
            assert_eq!(answer.exit, Exit::Success);
            assert!(answer.text.contains("prototype"), "missing in {line:?}");
        }
    }

    #[test]
    fn missing_functions_never_report_success() {
        for action in ["start", "status", "stop"] {
            let answer = run(&format!("cube {action} web-1"));
            assert_eq!(answer.exit, Exit::NotAvailable);
            assert!(answer.text.ends_with("not available yet"));
        }
    }

    #[test]
    fn wrong_input_is_a_usage_error() {
        for line in [
            "cube",
            "cube start",
            "cube start a b",
            "cube start ../x",
            "nonsense",
        ] {
            assert_eq!(run(line).exit, Exit::Usage, "accepted {line:?}");
        }
    }
}
