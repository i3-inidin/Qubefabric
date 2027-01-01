//! A server without a real helper, and an administrator who uses it.

use std::sync::{Arc, Mutex};

use qf_audit::{Entry, Journal, Line, Reading, Step};
use qf_control::{Control, Executor, Outcome};
use qf_crypto::{Purpose, SigningKey};
use qf_login::{Account, Accounts, Service};
use qf_protocol::{
    Command, Message, Order, Preview, Proof, Reply, request_content, sign_in_content,
};
use qf_types::{ErrorCode, Failure, Id};

/// The greeting of the only connection in these tests.
pub const NONCE: &str = "nonce";

/// What the helper says and what it was told to do.
#[derive(Clone, Default)]
pub struct Helper {
    /// The state it names.
    pub base: Arc<Mutex<u32>>,
    /// The effects it describes.
    pub facts: Arc<Mutex<String>>,
    /// Everything it was really told to do.
    pub calls: Arc<Mutex<Vec<String>>>,
}

impl Executor for Helper {
    fn run(&self, words: &[&str], input: &[u8]) -> Result<Outcome, Failure> {
        let text = if words[0] == "check" {
            let facts = self.facts.lock().unwrap();
            format!("{}\n{facts}", self.base.lock().unwrap())
        } else {
            let mut call = words.join(" ");
            if words[0] == "update-force" {
                call = format!("{call} for {}", String::from_utf8_lossy(input));
            }
            self.calls.lock().unwrap().push(call);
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

    fn unfinished(&self) -> Result<Vec<Entry>, Failure> {
        let entries = self.entries.lock().unwrap();
        let last = entries.last().cloned();
        Ok(last
            .filter(|entry| entry.step == Step::Confirmed)
            .into_iter()
            .collect())
    }

    fn order(&self, name: &str) -> Result<Vec<Line>, Failure> {
        let mut lines = self.read(0)?.lines;
        lines.retain(|line| line.entry.order == name);
        Ok(lines)
    }

    fn search(&self, _last: usize, _find: &str) -> Result<Reading, Failure> {
        let entries = self.entries.lock().unwrap();
        let lines = entries.iter().map(|entry| Line {
            number: 0,
            time: 0,
            previous: String::new(),
            entry: entry.clone(),
        });
        Ok(Reading {
            total: entries.len(),
            lines: lines.collect(),
            damage: Vec::new(),
            removed: 0,
        })
    }
}

/// The only account, as long as it exists.
#[derive(Clone)]
pub struct Admin(pub Arc<Mutex<Result<Account, Failure>>>);

impl Accounts for Admin {
    fn find(&self, name: &Id) -> Result<Account, Failure> {
        let account = self.0.lock().unwrap().clone()?;
        let missing = || Failure::new(ErrorCode::Denied, "there is no such account");
        (account.name == *name)
            .then_some(account)
            .ok_or_else(missing)
    }

    fn owner(&self, passkey: &[u8]) -> Result<Account, Failure> {
        let account = self.0.lock().unwrap().clone()?;
        let missing = || Failure::new(ErrorCode::Denied, "there is no such passkey");
        let known = account.passkeys.iter().any(|one| one.id == passkey);
        known.then_some(account).ok_or_else(missing)
    }

    fn address(&self) -> Result<Option<String>, Failure> {
        Ok(None)
    }

    fn service(&self) -> Result<Option<Service>, Failure> {
        Ok(None)
    }
}

/// The server under test.
pub struct Server {
    /// The service.
    pub control: Control<Helper, Memory>,
    /// Its helper.
    pub helper: Helper,
    /// Its audit.
    pub audit: Memory,
    /// Its accounts.
    pub accounts: Admin,
    /// The personal key of the administrator.
    pub person: SigningKey,
}

impl Server {
    /// A server with one administrator who holds these roles.
    pub fn new(roles: &[&str]) -> Self {
        let person = SigningKey::generate().unwrap();
        let account = Account {
            name: Id::parse("admin").unwrap(),
            key: person.public().ok(),
            roles: roles.iter().map(|&role| role.to_owned()).collect(),
            passkeys: Vec::new(),
            external: None,
        };
        let accounts = Admin(Arc::new(Mutex::new(Ok(account))));
        let (helper, audit) = (Helper::default(), Memory::default());
        *helper.facts.lock().unwrap() = "Start web-1\nProgram secret".to_owned();
        let known = Box::new(accounts.clone());
        let control = Control::new(known, helper.clone(), audit.clone()).unwrap();
        Self {
            control,
            helper,
            audit,
            accounts,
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
            proof: person.map(sign).map(Proof::Key),
        })
    }
}

/// Whether the answer is a success.
pub fn succeeded(reply: &Reply) -> bool {
    matches!(reply, Reply::Result { code: 0, .. })
}
