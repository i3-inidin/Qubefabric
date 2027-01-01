//! Reads the command and decides what to do.

use qf_protocol::{Command, CopyOrder, Order};

use crate::alert::{Receiver, alert};
use crate::backup::backup;
use crate::cube::cube;
use crate::help::HELP;
use crate::image::image;
use crate::log::{Forwarding, log};
use crate::machine::machine;
use crate::network::{address, connection, internet, port, site};
use crate::upkeep::{plain, update, window};

const ACCOUNT_EXAMPLE: &str = "qf account add kim --key kim.pub.pem --roles operation,logs";

const KMS_EXAMPLE: &str =
    "qf kms set --address https://kms.example.org:8200 --certificate kms.pem --key server-1";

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
    /// Replace a Cube by a new version.
    Update {
        /// Name of the Cube.
        cube: String,
        /// File with the manifest.
        manifest: String,
        /// Folder with the image.
        images: String,
    },
    /// An order without any files.
    Plain(Order),
    /// One that needs a passphrase.
    Locked(CopyOrder),
    /// Store a secret of this name.
    SetSecret(String),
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
    /// Let one Cube reach another one: from, to and port.
    Allow([String; 3]),
    /// No longer allow that.
    Withdraw([String; 3]),
    /// Let a Cube reach a target on the internet.
    AllowInternet([String; 2]),
    /// No longer allow that.
    WithdrawInternet([String; 2]),
    /// Lead visitors of a port to a Cube: port, and Cube with port.
    OpenPort {
        /// Port of the server.
        port: String,
        /// Name of the Cube and its port.
        to: [String; 2],
        /// Whether the Cube gets to know the addresses of its visitors.
        proxy_protocol: bool,
    },
    /// Close a port.
    ClosePort(String),
    /// Publish a website.
    AddSite {
        /// Its name.
        name: String,
        /// Name of the Cube and its port.
        to: [String; 2],
        /// Files with the certificate and its private key. Without them the
        /// server fetches a certificate.
        proof: Option<[String; 2]>,
    },
    /// Replace its certificate: name, and both files.
    SetCertificate(String, Option<[String; 2]>),
    /// Ask this authority for certificates: address, file with its certificate.
    SetAuthority(String, Option<String>),
    /// End a website.
    RemoveSite(String),
    /// Open the web interface at this name, with files like a website.
    SetAddress(String, Option<[String; 2]>),
    /// Decide who is told when something is wrong.
    SetAlerts(Receiver),
    /// Let a visitor into a website: its name and theirs. The password is missing.
    SetVisitor(String, String),
    /// Send logs to another server. Its password and certificate are missing.
    ForwardLogs(Forwarding),
    /// Connect the server to a KMS: address, file with its certificate, key.
    SetKms([String; 3]),
    /// Delete a volume.
    DeleteVolume {
        /// The Cube it belongs to.
        cube: String,
        /// Its name.
        volume: String,
    },
    /// Add a passkey of this name.
    InvitePasskey(String),
    /// Remove it.
    RemovePasskey(String),
    /// Let a person sign in: account, file with the public key, roles.
    AddAccount([String; 3]),
    /// Decide which roles somebody holds: account, roles.
    SetRoles([String; 2]),
    /// Use another personal key: file with its public part.
    ReplaceKey(String),
    /// No longer let them.
    RemoveAccount(String),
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
        ["account", "add", name, rest @ ..] => {
            match options(rest, ["--key", "--roles"], ACCOUNT_EXAMPLE) {
                Ok([key, roles]) => {
                    Action::Change(Draft::AddAccount([(*name).to_owned(), key, roles]))
                }
                Err(text) => Action::Refuse(text),
            }
        }
        ["account", "roles", name, roles] => {
            Action::Change(Draft::SetRoles([name, roles].map(|&word| word.to_owned())))
        }
        ["account", "replace-key", file] => Action::Change(Draft::ReplaceKey((*file).to_owned())),
        ["account", "remove", name] => Action::Change(Draft::RemoveAccount((*name).to_owned())),
        ["passkey", "add", name] => Action::Change(Draft::InvitePasskey((*name).to_owned())),
        ["passkey", "remove", name] => Action::Change(Draft::RemovePasskey((*name).to_owned())),
        ["login", account, "--key", key] => Action::SignIn {
            account: (*account).to_owned(),
            key: (*key).to_owned(),
        },
        ["logout"] => Action::SignOut,
        ["whoami"] => Action::Ask(Command::Account),
        ["role", "activate", role] => activate(role, "60"),
        ["role", "activate", role, "--minutes", minutes] => activate(role, minutes),
        ["role", "end"] => Action::Ask(Command::EndRole { role: None }),
        ["role", "end", role] => Action::Ask(Command::EndRole {
            role: Some((*role).to_owned()),
        }),
        ["server", rest @ ..] => machine(rest),
        ["update", rest @ ..] => update(rest),
        ["window", rest @ ..] => window(rest),
        ["backup", rest @ ..] => backup(rest),
        ["alert", rest @ ..] => alert(rest),
        ["order", name] => Action::Ask(Command::Order {
            order: (*name).to_owned(),
        }),
        ["audit"] => audit("20"),
        ["audit", "--last", count] => audit(count),
        ["cube", rest @ ..] => cube(rest),
        ["image", rest @ ..] => image(rest),
        ["connection", rest @ ..] => connection(rest),
        ["internet", rest @ ..] => internet(rest),
        ["port", rest @ ..] => port(rest),
        ["site", rest @ ..] => site(rest),
        ["address", rest @ ..] => address(rest),
        ["kms", "status"] => Action::Ask(Command::Kms),
        ["kms", "certificate"] => Action::Ask(Command::KmsCertificate),
        ["kms", "set", rest @ ..] => {
            match options(rest, ["--address", "--certificate", "--key"], KMS_EXAMPLE) {
                Ok(values) => Action::Change(Draft::SetKms(values)),
                Err(text) => Action::Refuse(text),
            }
        }
        ["log", rest @ ..] => log(rest),
        ["storage", "set", folder] => plain(Order::SetStorage {
            folder: (*folder).to_owned(),
        }),
        ["secret", "list"] => Action::Ask(Command::Secrets),
        ["secret", "set", name] => Action::Change(Draft::SetSecret((*name).to_owned())),
        ["secret", "remove", name] => plain(Order::RemoveSecret {
            name: (*name).to_owned(),
        }),
        ["volume", "list"] => Action::Ask(Command::Volumes),
        ["volume", "delete", cube, volume] => Action::Change(Draft::DeleteVolume {
            cube: (*cube).to_owned(),
            volume: (*volume).to_owned(),
        }),
        _ => unknown(),
    }
}

/// Reads `--name value` pairs in any order. All of them are needed.
pub fn options<const N: usize>(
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

/// Nothing that is known.
pub fn unknown() -> Action {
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
            "role end",
            "role end operation",
            "server",
            "update list",
            "audit",
            "order abc",
            "audit --last 5",
            "cube status web",
            "cube manifest web",
            "cube log web",
            "cube log web --last 5",
            "cube commands web",
            "image trusted",
            "image list",
            "image suggest sha256:abc",
            "connection list",
            "connection log db",
            "internet list",
            "internet log",
            "site list",
            "kms status",
            "kms certificate",
            "volume list",
            "secret list",
            "backup list",
            "alert list",
            "cube log web --find error --last 5",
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
            "cube update web --manifest m.json --images img",
            "cube back web",
            "cube remove web",
            "secret set password",
            "secret remove password",
            "update force web",
            "update force --server",
            "update cancel web",
            "update continue --server",
            "window set 22:00-04:00",
            "window set 22:00-04:00 --ask-at-end",
            "window clear",
            "backup set backups",
            "backup set backups --at 02:30 --keep 14",
            "backup off",
            "alert set https://hooks.example.org/one",
            "alert set smtps://mail.example.org --from a@example.org --to b@example.org --account a",
            "alert off",
            "alert test",
            "backup now",
            "backup cancel",
            "backup restore one/1",
            "backup restore one/1 --cube web",
            "backup set backups --at 02:30,14:30 --weeks 8 --months 12",
            "backup scope web settings",
            "backup try one/1 web --as web-trial",
            "backup export web",
            "backup import web-1 --as web",
            "backup delete-export web-1",
            "image fetch nginx:1.29",
            "image fetch nginx:1.29 --offline",
            "image fetch example.org/app --account kim --secret registry --offline",
            "image cancel",
            "image accept sha256:abc",
            "image remove sha256:abc",
            "image trust k.pub.pem",
            "image distrust abc",
            "kms set --address https://k --certificate k.pem --key one",
            "volume delete db data",
            "log move --to logs",
            "storage set /srv/data",
            "internet limit --memory 2048 --processor none",
            "internet restart",
            "passkey add laptop",
            "passkey remove laptop",
            "account add kim --key k.pub.pem --roles operation",
            "account roles kim operation,logs",
            "account replace-key k.pub.pem",
            "account remove kim",
            "connection allow --from app --to db --port 5432",
            "connection withdraw --port 5432 --from app --to db",
            "internet allow app",
            "internet allow app --to example.org:443",
            "internet withdraw app",
            "port open 25 --to mail:2525",
            "port open 25 --to mail:2525 --proxy-protocol",
            "port close 25",
            "site add www.example.org --to web:8080 --certificate a --key b",
            "site certificate www.example.org --certificate a --key b",
            "site remove www.example.org",
            "site add www.example.org --to web:8080 --automatic",
            "site certificate www.example.org --automatic",
            "site authority https://ca.example.org/directory --certificate ca.pem",
            "site authority default",
            "address set qubefabric.example.org",
            "address set qubefabric.example.org --certificate a --key b",
            "address clear",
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
        assert!(
            text.contains("missing: --manifest.")
                && text.contains("qf cube start web --manifest web.json")
        );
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
            "cube update web --manifest m.json",
            "cube back",
            "update force",
            "update force ../x",
            "window set",
            "cube status --force",
            "image sign img",
            "image fetch",
            "image fetch --offline",
            "image fetch example.org/app --account kim",
            "image sign img --key k.pem",
            "cube start web --images a --images b",
            "cube start web --images a --manifest",
            "image trust",
            "connection allow app db 5432",
            "connection allow --from app --to db",
            "internet allow",
            "internet allow app --to",
            "port open 25",
            "port open 25 --to mail",
            "site add www.example.org --to web --certificate a --key b",
            "site add www.example.org --to web:8080",
            "address set",
            "login admin",
            "kms set --address https://k",
            "volume delete db",
            "log move",
            "role activate operation --minutes soon",
            "nonsense",
        ] {
            assert!(matches!(run(line), Action::Refuse(_)), "accepted {line:?}");
        }
    }
}
