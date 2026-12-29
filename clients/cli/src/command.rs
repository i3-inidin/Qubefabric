//! Reads the command and decides what to do.

use qf_types::Id;

const HELP: &str = "\
Qubefabric prototype. Not released for operation, do not use real data.

Usage:
  qf version                      show the version
  qf cube start <name> --manifest <file> --images <folder>
                                  start a Cube from a local image folder
  qf cube status <name>           show what the Cube is really doing
  qf cube stop <name>             ask it to stop and wait for its end
  qf cube stop <name> --force     end it at once, unsaved work is lost

The cube commands need root rights.

Exit codes: 0 done, 1 failed, 2 wrong command, 3 not available yet,
4 the Cube is still running";

/// What `qf` does for a command.
#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    /// Prints a text.
    Show(String),
    /// Refuses a command that was not understood. Nothing happens.
    Refuse(String),
    /// Hands the order to the helper `qf-runtime` with these arguments.
    Runtime(Vec<String>),
}

/// Decides what to do for the arguments after the program name.
pub fn decide(arguments: &[String]) -> Action {
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    match words.as_slice() {
        [] | ["help" | "--help" | "-h"] => Action::Show(HELP.to_owned()),
        ["version" | "--version"] => Action::Show(format!(
            "qf {} (prototype, not released for operation)",
            env!("CARGO_PKG_VERSION")
        )),
        [
            "cube",
            "start",
            name,
            "--manifest",
            manifest,
            "--images",
            images,
        ]
        | [
            "cube",
            "start",
            name,
            "--images",
            images,
            "--manifest",
            manifest,
        ] => order(name, &["start", name, manifest, images]),
        ["cube", "status", name] => order(name, &["status", name]),
        ["cube", "stop", name] => order(name, &["stop", name]),
        ["cube", "stop", name, "--force"] => order(name, &["stop", name, "force"]),
        _ => Action::Refuse("unknown command, see: qf help".to_owned()),
    }
}

fn order(name: &str, words: &[&str]) -> Action {
    match Id::parse(name) {
        Ok(_) => Action::Runtime(words.iter().map(|&word| word.to_owned()).collect()),
        Err(reason) => Action::Refuse(format!("invalid Cube name: {reason}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(line: &str) -> Action {
        let words: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
        decide(&words)
    }

    fn runtime(line: &str) -> Action {
        Action::Runtime(line.split_whitespace().map(str::to_owned).collect())
    }

    #[test]
    fn help_and_version_name_the_prototype() {
        for line in ["", "help", "--help", "version", "--version"] {
            assert!(matches!(run(line), Action::Show(text) if text.contains("prototype")));
        }
    }

    #[test]
    fn cube_commands_become_orders() {
        let start = runtime("start web m.json img");
        assert_eq!(run("cube start web --manifest m.json --images img"), start);
        assert_eq!(run("cube start web --images img --manifest m.json"), start);
        assert_eq!(run("cube status web"), runtime("status web"));
        assert_eq!(run("cube stop web"), runtime("stop web"));
        assert_eq!(run("cube stop web --force"), runtime("stop web force"));
    }

    #[test]
    fn wrong_input_never_becomes_an_order() {
        for line in [
            "cube",
            "cube start web",
            "cube start web --manifest m.json",
            "cube stop web --now",
            "cube stop ../x",
            "cube status --force",
            "nonsense",
        ] {
            assert!(matches!(run(line), Action::Refuse(_)), "accepted {line:?}");
        }
    }
}
