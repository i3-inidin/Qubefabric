//! Reads the command and decides what to do.

use qf_protocol::Command;
use qf_types::Id;

const HELP: &str = "\
Qubefabric prototype. Not released for operation, do not use real data.

Sign in:
  qf account key <file>           create your personal key with a passphrase
  qf login <account> --key <file> sign in
  qf whoami                       show your account and your roles
  qf role activate <role> [--minutes <number>]
                                  activate a role, 60 minutes without a number
  qf logout                       end the session and all roles

Look, always possible:
  qf server                       show the server and its protection
  qf cube status <name>           show what the Cube is really doing
  qf image trusted                list the accepted image keys
  qf order <name>                 show what became of an order
  qf audit [--last <number>]      show who did what, 20 entries without a number

Change, after a preview and your confirmation:
  qf cube start <name> --manifest <file> --images <folder>
                                  start a Cube, role operation
  qf cube stop <name>             ask it to stop and wait, role operation
  qf cube stop <name> --force     ask it, and end it when its time is up. Unsaved
                                  work is lost then,
                                  role forced-end
  qf image trust <public key>     accept images signed with this key,
                                  role image-trust
  qf image distrust <key name>    no longer accept them, role image-trust

Without a server:
  qf image key <file>             create a key for signing images
  qf image sign <folder> --key <file> --source <where it comes from> [--offline]
                                  list its packages, ask osv.dev for their known
                                  weaknesses and accept it. Only names and versions
                                  of packages are sent, with --offline nothing
  qf version                      show the version

Exit codes: 0 done, 1 failed or refused, 2 wrong command, 3 not available yet,
4 the Cube is still running, 5 the order is still being carried out";

const START_EXAMPLE: &str = "qf cube start web --manifest web.json --images images/web";
const SIGN_EXAMPLE: &str =
    "qf image sign images/web --key operator.pem --source docker.io/library/nginx:1.29";

/// What `qf` does for a command.
#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    /// Prints a text.
    Show(String),
    /// Refuses a command that was not understood. Nothing happens.
    Refuse(String),
    /// Calls the program for signing images.
    Sign(Vec<String>),
    /// Creates a personal key in this file.
    CreateKey(String),
    /// Opens a session.
    SignIn {
        /// Name of the account.
        account: String,
        /// File with the personal key.
        key: String,
    },
    /// Ends the session.
    SignOut,
    /// Asks the server something.
    Ask(Command),
    /// Changes something after preview and confirmation.
    Change(Draft),
}

/// An order whose files have not been read yet.
#[derive(Debug, PartialEq, Eq)]
pub enum Draft {
    /// Start a Cube.
    Start {
        /// Name of the Cube.
        cube: String,
        /// File with the manifest.
        manifest: String,
        /// Folder with the image.
        images: String,
    },
    /// Ask a Cube to stop.
    Stop {
        /// Name of the Cube.
        cube: String,
    },
    /// End a Cube at once.
    ForceEnd {
        /// Name of the Cube.
        cube: String,
    },
    /// Accept images signed with a key.
    Trust {
        /// File with the public key.
        file: String,
    },
    /// No longer accept them.
    Distrust {
        /// Name of the key.
        key: String,
    },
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
        ["account", "key", file] => Action::CreateKey((*file).to_owned()),
        ["login", account, "--key", key] => Action::SignIn {
            account: (*account).to_owned(),
            key: (*key).to_owned(),
        },
        ["logout"] => Action::SignOut,
        ["whoami"] => Action::Ask(Command::Account),
        ["role", "activate", role] => activate(role, "60"),
        ["role", "activate", role, "--minutes", minutes] => activate(role, minutes),
        ["server"] => Action::Ask(Command::Server),
        ["order", name] => Action::Ask(Command::Order {
            order: (*name).to_owned(),
        }),
        ["audit"] => audit("20"),
        ["audit", "--last", count] => audit(count),
        ["cube", rest @ ..] => cube(rest),
        ["image", rest @ ..] => image(rest),
        _ => unknown(),
    }
}

fn cube(words: &[&str]) -> Action {
    let (name, action) = match words {
        ["start", name, rest @ ..] => {
            let values = match options(rest, ["--manifest", "--images"], START_EXAMPLE) {
                Ok(values) => values,
                Err(text) => return Action::Refuse(text),
            };
            let [manifest, images] = values;
            let cube = (*name).to_owned();
            let draft = Draft::Start {
                cube,
                manifest,
                images,
            };
            (name, Action::Change(draft))
        }
        ["status", name] => {
            let cube = (*name).to_owned();
            (name, Action::Ask(Command::Status { cube }))
        }
        ["stop", name] => {
            let cube = (*name).to_owned();
            (name, Action::Change(Draft::Stop { cube }))
        }
        ["stop", name, "--force"] => {
            let cube = (*name).to_owned();
            (name, Action::Change(Draft::ForceEnd { cube }))
        }
        _ => return unknown(),
    };
    match Id::parse(name) {
        Ok(_) => action,
        Err(reason) => Action::Refuse(format!("invalid Cube name: {reason}")),
    }
}

fn image(words: &[&str]) -> Action {
    let sign = |words: &[&str]| Action::Sign(words.iter().map(|&w| w.to_owned()).collect());
    match words {
        ["key", file] => sign(&["key", file]),
        ["sign", folder, rest @ ..] if !folder.starts_with("--") => {
            let mode = if rest.contains(&"--offline") {
                "offline"
            } else {
                "online"
            };
            let rest: Vec<&str> = rest
                .iter()
                .copied()
                .filter(|&word| word != "--offline")
                .collect();
            match options(&rest, ["--key", "--source"], SIGN_EXAMPLE) {
                Ok([key, source]) => sign(&["sign", folder, &key, &source, mode]),
                Err(text) => Action::Refuse(text),
            }
        }
        ["trust", file] => Action::Change(Draft::Trust {
            file: (*file).to_owned(),
        }),
        ["distrust", key] => Action::Change(Draft::Distrust {
            key: (*key).to_owned(),
        }),
        ["trusted"] => Action::Ask(Command::TrustedKeys),
        _ => unknown(),
    }
}

/// Reads `--name value` pairs in any order. All of them are needed.
fn options<const N: usize>(
    words: &[&str],
    names: [&str; N],
    example: &str,
) -> Result<[String; N], String> {
    let hint = format!("For example:\n  {example}");
    let mut values = [const { None }; N];
    for pair in words.chunks(2) {
        let place = names.iter().position(|name| *name == pair[0]);
        let Some(place) = place.filter(|&place| values[place].is_none()) else {
            return Err(format!("{:?} is not understood here. {hint}", pair[0]));
        };
        values[place] = pair.get(1).map(|&value| value.to_owned());
    }
    let missing: Vec<&str> = names
        .into_iter()
        .zip(&values)
        .filter(|(_, value)| value.is_none())
        .map(|(name, _)| name)
        .collect();
    if missing.is_empty() {
        return Ok(values.map(Option::unwrap_or_default));
    }
    Err(format!("missing: {}. {hint}", missing.join(", ")))
}

fn activate(role: &str, minutes: &str) -> Action {
    minutes.parse().map_or_else(
        |_| Action::Refuse("the minutes must be a number".to_owned()),
        |minutes| {
            let role = role.to_owned();
            Action::Ask(Command::Activate { role, minutes })
        },
    )
}

fn audit(count: &str) -> Action {
    count.parse().map_or_else(
        |_| Action::Refuse("the count must be a number".to_owned()),
        |last| Action::Ask(Command::Audit { last }),
    )
}

fn unknown() -> Action {
    Action::Refuse("unknown command, see: qf help".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(line: &str) -> Action {
        let words: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
        decide(&words)
    }

    #[test]
    fn help_and_version_name_the_prototype() {
        for line in ["", "help", "--help", "version", "--version"] {
            assert!(matches!(run(line), Action::Show(text) if text.contains("prototype")));
        }
    }

    #[test]
    fn looking_needs_no_confirmation() {
        for line in [
            "whoami",
            "server",
            "audit",
            "order abc",
            "audit --last 5",
            "cube status web",
            "image trusted",
        ] {
            assert!(matches!(run(line), Action::Ask(_)), "{line}");
        }
    }

    #[test]
    fn every_change_goes_through_a_preview() {
        for line in [
            "cube start web --manifest m.json --images img",
            "cube start web --images img --manifest m.json",
            "cube stop web",
            "cube stop web --force",
            "image trust k.pub.pem",
            "image distrust abc",
        ] {
            assert!(matches!(run(line), Action::Change(_)), "{line}");
        }
        let cube = "web".to_owned();
        assert_eq!(run("cube stop web"), Action::Change(Draft::Stop { cube }));
    }

    #[test]
    fn a_missing_part_is_named_with_an_example() {
        let Action::Refuse(text) = run("cube start web --images image") else {
            unreachable!("it was accepted");
        };
        assert!(text.contains("missing: --manifest.") && text.contains(START_EXAMPLE));
    }

    #[test]
    fn signing_asks_for_weaknesses_unless_told_otherwise() {
        let words = |mode: &str| {
            let words = ["sign", "img", "k", "s", mode];
            Action::Sign(words.iter().map(|&word| word.to_owned()).collect())
        };
        let line = "image sign img --source s --key k";
        assert_eq!(run(line), words("online"));
        assert_eq!(run(&format!("{line} --offline")), words("offline"));
    }

    #[test]
    fn a_role_ends_after_an_hour_unless_told_otherwise() {
        let expect = |minutes| {
            let role = "operation".to_owned();
            Action::Ask(Command::Activate { role, minutes })
        };
        assert_eq!(run("role activate operation"), expect(60));
        assert_eq!(run("role activate operation --minutes 5"), expect(5));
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
            "image sign img --key k.pem",
            "cube start web --images a --images b",
            "cube start web --images a --manifest",
            "image trust",
            "login admin",
            "role activate operation --minutes soon",
            "nonsense",
        ] {
            assert!(matches!(run(line), Action::Refuse(_)), "accepted {line:?}");
        }
    }
}
