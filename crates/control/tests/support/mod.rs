//! A server without a real helper, and an administrator who uses it.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use qf_audit::{Entry, Journal, Line, Reading};
use qf_control::{Control, Executor, Outcome};
use qf_crypto::{Purpose, SigningKey};
use qf_login::Accounts;
use qf_protocol::{
    Command, Message, Order, Preview, Reply, request_content, sign_in_content,
};
use qf_types::{ErrorCode, Failure, Id};

/// The greeting of the only connection in these tests.
pub const NONCE: &str = "nonce";

/// What the helper says and what it was told to do.
#[derive(Clone, Default)]
pub struct Helper {
    /// The effects it describes.
    pub facts: Arc<Mutex<String>>,
    /// Everything it was really told to do.
    pub calls: Arc<Mutex<Vec<String>>>,
}

impl Executor for Helper {
    fn run(&self, words: &[&str], _input: &[u8]) -> Result<Outcome, Failure> {
        let text = if words[0] == "check" {
            self.facts.lock().unwrap().clone()
        } else {
            self.calls.lock().unwrap().push(words.join(" "));
            "it is done".to_owned()
        };
        Ok(Outcome { code: 0, text })
    }
}

/// An audit in memory that can be full.
#[derive(Clone, Default)]
pub struct Memory {
    /// What was recorded.
    pub entries: Arc<Mutex<Vec<Entry>>>,
    /// Whether nothing more fits in.
    pub full: Arc<Mutex<bool>>,
}

impl Journal for Memory {
    fn record(&self, entry: Entry) -> Result<(), Failure> {
        if *self.full.lock().unwrap() {
            return Err(Failure::new(ErrorCode::Unavailable, "the disk is full"));
        }
        self.entries.lock().unwrap().push(entry);
        Ok(())
    }

    fn read(&self) -> Result<Reading, Failure> {
        let entries = self.entries.lock().unwrap();
        let lines = entries.iter().map(|entry| Line {
            number: 0,
            time: 0,
            previous: String::new(),
            entry: entry.clone(),
        });
        Ok(Reading {
            lines: lines.collect(),
            damage: Vec::new(),
        })
    }
}

/// The server under test. Its accounts are removed at the end.
pub struct Server {
    /// The service.
    pub control: Control<Helper, Memory>,
    /// Its helper.
    pub helper: Helper,
    /// Its audit.
    pub audit: Memory,
    /// Folder of the accounts.
    pub folder: PathBuf,
    /// The personal key of the administrator.
    pub person: SigningKey,
}

impl Server {
    /// A server with one administrator who holds these roles.
    pub fn new(test: &str, roles: &[&str]) -> Self {
        let name = format!("qf-control-{test}-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        let accounts = Accounts::new(folder.clone());
        let person = SigningKey::generate().unwrap();
        let admin = Id::parse("admin").unwrap();
        accounts
            .create_first(&admin, &person.public().unwrap(), roles)
            .unwrap();
        let (helper, audit) = (Helper::default(), Memory::default());
        *helper.facts.lock().unwrap() = "Start web-1\nProgram secret".to_owned();
        let control = Control::new(accounts, helper.clone(), audit.clone()).unwrap();
        Self {
            control,
            helper,
            audit,
            folder,
            person,
        }
    }

    /// Signs in with this key.
    pub fn sign_in(&self, person: &SigningKey) -> Result<Client<'_>, Reply> {
        let key = SigningKey::generate().unwrap();
        let session_key = key.public().unwrap().as_raw().to_vec();
        let content = sign_in_content(NONCE, "admin", &session_key);
        let message = Message::SignIn {
            account: "admin".to_owned(),
            session_key,
            signature: person.sign(Purpose::SignIn, &content).unwrap(),
        };
        match self.control.answer(NONCE, &message) {
            Reply::SignedIn { session, .. } => Ok(Client {
                server: self,
                session,
                key,
            }),
            reply => Err(reply),
        }
    }

    /// Everything the helper was told to do.
    pub fn calls(&self) -> Vec<String> {
        self.helper.calls.lock().unwrap().clone()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

/// A signed-in administrator.
pub struct Client<'a> {
    server: &'a Server,
    session: String,
    key: SigningKey,
}

impl Client<'_> {
    /// The signed message for a command.
    pub fn message(&self, command: &Command) -> Message {
        let body = serde_json::to_string(command).unwrap();
        let content = request_content(NONCE, &self.session, &body);
        Message::Request {
            session: self.session.clone(),
            signature: self.key.sign(Purpose::Request, &content).unwrap(),
            body,
        }
    }

    /// Sends a command.
    pub fn ask(&self, command: &Command) -> Reply {
        self.server.control.answer(NONCE, &self.message(command))
    }

    /// Activates a role.
    pub fn activate(&self, role: &str) -> Reply {
        let role = role.to_owned();
        self.ask(&Command::Activate { role, minutes: 5 })
    }

    /// Asks for a preview.
    pub fn preview(&self, order: &Order) -> Preview {
        let order = order.clone();
        match self.ask(&Command::Preview { order }) {
            Reply::Preview(preview) => preview,
            reply => panic!("no preview: {reply:?}"),
        }
    }

    /// Confirms a preview, with the personal key if one is given.
    pub fn confirm(&self, preview: &Preview, order: &Order, person: Option<&SigningKey>) -> Reply {
        let digest = preview.digest(order);
        let sign = |key: &SigningKey| key.sign(Purpose::Confirmation, digest.as_bytes()).unwrap();
        self.ask(&Command::Execute {
            preview: preview.name.clone(),
            order: order.clone(),
            digest: digest.to_string(),
            proof: person.map(sign),
        })
    }
}

/// Whether the answer is a success.
pub fn succeeded(reply: &Reply) -> bool {
    matches!(reply, Reply::Result { code: 0, .. })
}
