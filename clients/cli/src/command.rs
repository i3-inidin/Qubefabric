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
  qf audit [--last <number>]      show who did what, 20 entries without a number

Change, after a preview and your confirmation:
  qf cube start <name> --manifest <file> --images <folder>
                                  start a Cube, role operation
  qf cube stop <name>             ask it to stop and wait, role operation
  qf cube stop <name> --force     end it at once, unsaved work is lost,
                                  role forced-end
  qf image trust <public key>     accept images signed with this key,
                                  role image-trust
  qf image distrust <key name>    no longer accept them, role image-trust

Without a server:
  qf image key <file>             create a key for signing images
  qf image sign <folder> --key <file>
                                  check an image and approve it
  qf version                      show the version

Exit codes: 0 done, 1 failed or refused, 2 wrong command, 3 not available yet,
4 the Cube is still running";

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
        ["audit"] => audit("20"),
        ["audit", "--last", count] => audit(count),
        ["cube", rest @ ..] => cube(rest),
        ["image", rest @ ..] => image(rest),
        _ => unknown(),
    }
}

fn cube(words: &[&str]) -> Action {
    let (name, action) = match words {
        ["start", name, "--manifest", manifest, "--images", images]
        | ["start", name, "--images", images, "--manifest", manifest] => {
            let draft = Draft::Start {
                cube: (*name).to_owned(),
                manifest: (*manifest).to_owned(),
                images: (*images).to_owned(),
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
        ["sign", folder, "--key", file] | ["sign", "--key", file, folder] => {
            sign(&["sign", folder, file])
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
            "image trust",
            "login admin",
            "role activate operation --minutes soon",
            "nonsense",
        ] {
            assert!(matches!(run(line), Action::Refuse(_)), "accepted {line:?}");
        }
    }
}
