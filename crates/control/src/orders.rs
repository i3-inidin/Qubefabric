//! Translates orders for the helper with root rights.

use std::borrow::Cow;
use std::path::Path;

use qf_access::{Action, Role};
use qf_capability::{Connection, Entry, Exit, Site};
use qf_crypto::Fingerprint;
use qf_protocol::{Order, exit};
use qf_types::{ErrorCode, Failure, Id, OrFail};
use serde_json::json;

/// The helper that really does the work.
pub trait Executor: Send + Sync {
    /// Runs the helper with these words and this input.
    ///
    /// # Errors
    ///
    /// Fails if it is unclear what the helper has done.
    fn run(&self, words: &[&str], input: &[u8]) -> Result<Outcome, Failure>;
}

/// The answer of the helper.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    /// Its exit code, 0 for success.
    pub code: u8,
    /// Its output for people.
    pub text: String,
}

/// What an order would do, and the state of the server this is based on.
#[derive(Debug, PartialEq, Eq)]
pub struct Described {
    /// Changes with everything the order depends on.
    pub base: String,
    /// For people.
    pub text: String,
}

/// An order with checked fields. Only this can reach the helper.
pub struct Checked<'a> {
    /// What it is.
    pub action: Action,
    /// What it is about. Two orders for the same target never overlap.
    pub target: String,
    words: Vec<&'a str>,
    input: Cow<'a, [u8]>,
}

impl<'a> Checked<'a> {
    /// Checks the fields of an order that the account `me` gives.
    pub fn new(order: &'a Order, me: &'a str) -> Result<Self, Failure> {
        let (action, target, words, input) = match order {
            Order::StartCube {
                cube,
                manifest,
                images,
            } => {
                if !Path::new(images).is_absolute() {
                    let text = "the image folder must be an absolute path";
                    return Err(Failure::new(ErrorCode::Invalid, text));
                }
                let words = vec!["start", name(cube)?, images];
                (Action::StartCube, cube, words, manifest.as_bytes())
            }
            Order::StopCube { cube } => {
                (Action::StopCube, cube, vec!["stop", name(cube)?], &[][..])
            }
            Order::ForceEnd { cube } => {
                let words = vec!["force-end", name(cube)?];
                (Action::ForceEnd, cube, words, &[][..])
            }
            Order::TrustKey { key } => {
                let words = vec!["trust"];
                return Ok(Self::keys(Action::TrustKey, words, key.as_bytes()));
            }
            Order::DistrustKey { key } => {
                Fingerprint::parse(key)?;
                return Ok(Self::keys(Action::DistrustKey, vec!["distrust", key], &[]));
            }
            Order::Allow { from, to, port } => {
                return Self::connection(Action::Allow, ["allow", from, to, port]);
            }
            Order::Withdraw { from, to, port } => {
                return Self::connection(Action::Withdraw, ["withdraw", from, to, port]);
            }
            Order::AllowInternet { cube, to } => {
                return Self::exit(Action::AllowExit, ["internet-allow", cube, to]);
            }
            Order::WithdrawInternet { cube, to } => {
                return Self::exit(Action::WithdrawExit, ["internet-withdraw", cube, to]);
            }
            Order::OpenPort {
                port,
                cube,
                at,
                proxy_protocol,
            } => {
                let how = if *proxy_protocol { "proxy" } else { "plain" };
                Entry::parse(port, cube, at, how)?;
                let words = vec!["port-open", port, cube, at, how];
                return Ok(Self::port(Action::OpenPort, port, words));
            }
            Order::ClosePort { port } => {
                return Ok(Self::port(
                    Action::ClosePort,
                    port,
                    vec!["port-close", port],
                ));
            }
            Order::AddSite {
                name,
                cube,
                port,
                certificate,
                key,
            } => {
                Site::parse(name, cube, port)?;
                let words = vec!["site-add", name, cube, port];
                return Self::site(Action::AddSite, name, words, Some([certificate, key]));
            }
            Order::SetCertificate {
                name,
                certificate,
                key,
            } => {
                let words = vec!["site-certificate", name];
                let proof = Some([certificate, key]);
                return Self::site(Action::SetCertificate, name, words, proof);
            }
            Order::RemoveSite { name } => {
                return Self::site(Action::RemoveSite, name, vec!["site-remove", name], None);
            }
            Order::SetKms {
                address,
                authority,
                key,
            } => {
                let fields = json!({ "address": address, "authority": authority, "key": key });
                return Ok(Self {
                    action: Action::SetKms,
                    target: "connection to the KMS".to_owned(),
                    words: vec!["kms-set"],
                    input: fields.to_string().into_bytes().into(),
                });
            }
            Order::InvitePasskey { name: passkey } => {
                let words = vec!["passkey-invite", me, name(passkey)?];
                return Ok(Self::account(Action::InvitePasskey, me, words, Vec::new()));
            }
            Order::RemovePasskey { name: passkey } => {
                let words = vec!["passkey-remove", me, name(passkey)?];
                return Ok(Self::account(Action::RemovePasskey, me, words, Vec::new()));
            }
            Order::AddAccount {
                account,
                key,
                roles,
            } => {
                let known = |role: &String| Role::parse(role).is_some();
                if let Some(role) = roles.iter().find(|&role| !known(role)) {
                    let text = format!("there is no role {role:?}");
                    return Err(Failure::new(ErrorCode::Invalid, text));
                }
                let fields = json!({ "key": key, "roles": roles }).to_string();
                let words = vec!["account-add", name(account)?];
                let input = fields.into_bytes();
                return Ok(Self::account(Action::AddAccount, account, words, input));
            }
            Order::RemoveAccount { account } => {
                let words = vec!["account-remove", name(account)?];
                return Ok(Self::account(
                    Action::RemoveAccount,
                    account,
                    words,
                    Vec::new(),
                ));
            }
            Order::MoveLogs { to } => {
                return Ok(Self {
                    action: Action::MoveLogs,
                    target: "logs".to_owned(),
                    words: vec!["log-move", to],
                    input: Cow::default(),
                });
            }
            Order::DeleteVolume { cube, volume } => {
                // The same target as for a start: both never happen together.
                let words = vec!["volume-delete", name(cube)?, name(volume)?];
                (Action::DeleteVolume, cube, words, &[][..])
            }
        };
        Ok(Self {
            action,
            target: format!("cube {target}"),
            words,
            input: input.into(),
        })
    }

    fn keys(action: Action, words: Vec<&'a str>, input: &'a [u8]) -> Self {
        Self {
            action,
            target: "image keys".to_owned(),
            words,
            input: input.into(),
        }
    }

    fn account(action: Action, name: &str, words: Vec<&'a str>, input: Vec<u8>) -> Self {
        Self {
            action,
            target: format!("account {name}"),
            words,
            input: input.into(),
        }
    }

    fn connection(action: Action, words: [&'a str; 4]) -> Result<Self, Failure> {
        let [_, from, to, port] = words;
        let rule = Connection::parse(from, to, port)?;
        Ok(Self {
            action,
            target: format!("connection {rule}"),
            words: words.to_vec(),
            input: Cow::default(),
        })
    }

    fn exit(action: Action, words: [&'a str; 3]) -> Result<Self, Failure> {
        let [_, cube, to] = words;
        Ok(Self {
            action,
            target: Exit::parse(cube, to)?.to_string(),
            words: words.to_vec(),
            input: Cow::default(),
        })
    }

    fn site(
        action: Action,
        name: &str,
        words: Vec<&'a str>,
        proof: Option<[&String; 2]>,
    ) -> Result<Self, Failure> {
        let input = proof.map(|[certificate, key]| {
            let fields = json!({ "certificate": certificate, "key": key });
            fields.to_string().into_bytes()
        });
        Ok(Self {
            action,
            target: format!("website {}", Site::name(name)?),
            words,
            input: input.unwrap_or_default().into(),
        })
    }

    fn port(action: Action, port: &str, words: Vec<&'a str>) -> Self {
        Self {
            action,
            target: format!("port {port}"),
            words,
            input: Cow::default(),
        }
    }

    /// Asks the helper what the order would do. Changes nothing.
    pub fn describe(&self, executor: &impl Executor) -> Result<Described, Failure> {
        let mut words = vec!["check"];
        words.extend(&self.words);
        let outcome = executor.run(&words, &self.input)?;
        match outcome.code {
            0 => {
                // The helper names the state in its first line.
                let (base, text) = outcome.text.split_once('\n').ok_or_else(|| {
                    Failure::new(ErrorCode::UnknownOutcome, "the helper named no state")
                })?;
                Ok(Described {
                    base: base.to_owned(),
                    text: text.to_owned(),
                })
            }
            exit::NOT_AVAILABLE => {
                let text = outcome.text.trim_end_matches(": not available yet");
                Err(Failure::not_available_yet(text))
            }
            _ => Err(Failure::new(ErrorCode::Invalid, outcome.text)),
        }
    }

    /// Carries the order out.
    pub fn run(&self, executor: &impl Executor) -> Result<Outcome, Failure> {
        executor.run(&self.words, &self.input)
    }
}

/// Checks the name of a Cube or volume.
pub fn name(text: &str) -> Result<&str, Failure> {
    Id::parse(text).or_fail(ErrorCode::Invalid, "invalid name")?;
    Ok(text)
}
