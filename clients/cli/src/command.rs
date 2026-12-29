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

  qf image key <file>             create a key for signing images
  qf image sign <folder> --key <file>
                                  check an image and approve it
  qf image trust <public key>     accept images signed with this key
  qf image distrust <key name>    no longer accept them
  qf image trusted                list the accepted keys

The cube commands, trust and distrust need root rights.

Exit codes: 0 done, 1 failed, 2 wrong command, 3 not available yet,
4 the Cube is still running";

/// The helper with root rights and the one that signs images.
const RUNTIME: &str = "qf-runtime";
const SIGNER: &str = "qf-sign-image";

/// What `qf` does for a command.
#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    /// Prints a text.
    Show(String),
    /// Refuses a command that was not understood. Nothing happens.
    Refuse(String),
    /// Hands the order to a helper program with these arguments.
    Order(&'static str, Vec<String>),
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
        ] => cube(name, &["start", name, manifest, images]),
        ["cube", "status", name] => cube(name, &["status", name]),
        ["cube", "stop", name] => cube(name, &["stop", name]),
        ["cube", "stop", name, "--force"] => cube(name, &["stop", name, "force"]),
        ["image", "key", file] => order(SIGNER, &["key", file]),
        ["image", "sign", folder, "--key", file] | ["image", "sign", "--key", file, folder] => {
            order(SIGNER, &["sign", folder, file])
        }
        ["image", action @ ("trust" | "distrust"), key] => order(RUNTIME, &[action, key]),
        ["image", "trusted"] => order(RUNTIME, &["trusted"]),
        _ => Action::Refuse("unknown command, see: qf help".to_owned()),
    }
}

fn order(program: &'static str, words: &[&str]) -> Action {
    Action::Order(program, words.iter().map(|&word| word.to_owned()).collect())
}

fn cube(name: &str, words: &[&str]) -> Action {
    match Id::parse(name) {
        Ok(_) => order(RUNTIME, words),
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
        order(RUNTIME, &line.split_whitespace().collect::<Vec<_>>())
    }

    #[test]
    fn signing_goes_to_the_program_without_root_rights() {
        let sign = order(SIGNER, &["sign", "img", "k.pem"]);
        assert_eq!(run("image sign img --key k.pem"), sign);
        assert_eq!(run("image key k.pem"), order(SIGNER, &["key", "k.pem"]));
        assert_eq!(run("image trust k.pub.pem"), runtime("trust k.pub.pem"));
        assert_eq!(run("image trusted"), runtime("trusted"));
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
            "image sign img",
            "image trust",
            "nonsense",
        ] {
            assert!(matches!(run(line), Action::Refuse(_)), "accepted {line:?}");
        }
    }
}
