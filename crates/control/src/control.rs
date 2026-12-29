//! Answers the messages of clients.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use qf_access::Role;
use qf_approval::Activations;
use qf_audit::{Entry, Journal, Step};
use qf_crypto::PublicKey;
use qf_login::{Account, Accounts, LONGEST_MINUTES, Session, Sessions};
use qf_protocol::{Command, Message, Reply, request_content, sign_in_content};
use qf_types::{ErrorCode, Failure, Id, OrFail};

use crate::orders::{Executor, Outcome, name};
use crate::previews::Previews;
use crate::views;

/// Failed sign-ins are recorded at most this often, with their number.
/// Otherwise anybody could fill the disk with them.
const REFUSAL_INTERVAL: Duration = Duration::from_secs(10);
/// Most lines of the output of a Cube in one answer.
const MOST_LINES: u32 = 5000;
/// Added to an answer if the audit has a gap.
pub(crate) const UNRECORDED: &str = "\nWARNING: this could not be recorded in the audit";

/// The service behind all user interfaces.
pub struct Control<E, J> {
    accounts: Box<dyn Accounts>,
    pub(crate) executor: E,
    pub(crate) journal: J,
    pub(crate) state: Mutex<State>,
}

#[derive(Default)]
pub(crate) struct State {
    sessions: Sessions,
    roles: HashMap<String, Activations>,
    pub(crate) previews: Previews,
    /// Targets of orders that are being carried out.
    pub(crate) busy: HashSet<String>,
    refusals: u64,
    refusal_recorded: Option<Instant>,
}

/// The person behind a request.
pub(crate) struct Caller<'a> {
    /// Name of the session.
    pub(crate) name: &'a str,
    session: Session,
    pub(crate) account: Account,
    held: Vec<Role>,
}

impl<E: Executor, J: Journal> Control<E, J> {
    /// Starts the service. Orders whose end nobody saw are marked as unclear.
    ///
    /// # Errors
    ///
    /// Fails if the audit cannot be read or written.
    pub fn new(accounts: Box<dyn Accounts>, executor: E, journal: J) -> Result<Self, Failure> {
        for entry in journal.unfinished()? {
            let detail = "the service ended before the result was known".to_owned();
            let step = Step::Unclear;
            journal.record(Entry {
                step,
                detail,
                ..entry
            })?;
        }
        journal.record(event("server", "service-start", "", Step::Done, ""))?;
        Ok(Self {
            accounts,
            executor,
            journal,
            state: Mutex::default(),
        })
    }

    /// Answers one message. `nonce` is what this connection was greeted with.
    pub fn answer(&self, nonce: &str, message: &Message) -> Reply {
        let reply = match message {
            Message::SignIn {
                account,
                session_key,
                signature,
            } => self.sign_in(nonce, account, session_key, signature),
            Message::Request {
                session,
                body,
                signature,
            } => self
                .caller(nonce, session, body, signature)
                .and_then(|caller| self.obey(&caller, body)),
        };
        reply.unwrap_or_else(|failure| Reply::from(&failure))
    }

    fn sign_in(
        &self,
        nonce: &str,
        account: &str,
        key: &[u8],
        signature: &[u8],
    ) -> Result<Reply, Failure> {
        let content = sign_in_content(nonce, account, key);
        let found = Id::parse(account)
            .or_fail(ErrorCode::Denied, "account")
            .and_then(|name| self.accounts.find(&name));
        if let Err(failure) = &found
            && failure.code() != ErrorCode::Denied
        {
            // A fault of the server. It says nothing about any account.
            return Err(failure.clone());
        }
        let opened = found.and_then(|account| {
            let key = PublicKey::from_raw(key)?;
            self.state()
                .sessions
                .open(&account, key, &content, signature)
        });
        let Ok(session) = opened else {
            self.count_refusal();
            // Does not say why: that would reveal which accounts exist.
            return Err(Failure::new(ErrorCode::Denied, "sign-in refused"));
        };
        if let Err(failure) = self
            .journal
            .record(event(account, "sign-in", "", Step::Done, ""))
        {
            self.state().sessions.close(&session);
            return Err(failure);
        }
        let minutes = LONGEST_MINUTES;
        Ok(Reply::SignedIn { session, minutes })
    }

    fn count_refusal(&self) {
        let mut state = self.state();
        state.refusals += 1;
        let recently = |at: Instant| at.elapsed() < REFUSAL_INTERVAL;
        if state.refusal_recorded.is_some_and(recently) {
            return;
        }
        state.refusal_recorded = Some(Instant::now());
        let count = std::mem::take(&mut state.refusals);
        drop(state);
        let detail = format!("{count} since the last such entry");
        let entry = event("unknown", "sign-in", "", Step::Refused, &detail);
        // Nobody was let in, so a missing entry opens nothing.
        let _ = self.journal.record(entry);
    }

    /// Finds out who is asking. Everything is read anew for every request.
    fn caller<'a>(
        &self,
        nonce: &str,
        name: &'a str,
        body: &str,
        signature: &[u8],
    ) -> Result<Caller<'a>, Failure> {
        let content = request_content(nonce, name, body);
        let session = self.state().sessions.verify(name, &content, signature)?;
        let account = self.accounts.find(&session.account)?;
        if account.key.fingerprint() != session.personal_key {
            self.state().sessions.close(name);
            let text = "the key of this account was replaced, please sign in again";
            return Err(Failure::new(ErrorCode::Denied, text));
        }
        let held = account.roles.iter().filter_map(|role| Role::parse(role));
        Ok(Caller {
            name,
            session,
            held: held.collect(),
            account,
        })
    }

    fn obey(&self, caller: &Caller<'_>, body: &str) -> Result<Reply, Failure> {
        let command: Command = serde_json::from_str(body).or_fail(ErrorCode::Invalid, "request")?;
        match command {
            Command::Account => {
                let state = self.state();
                let active = state.roles.get(caller.name);
                Ok(done(views::account(&caller.session, &caller.held, active)))
            }
            Command::SignOut => {
                let mut state = self.state();
                state.sessions.close(caller.name);
                state.roles.remove(caller.name);
                drop(state);
                // Ending access must always be possible, recorded or not.
                let entry = caller.event("sign-out", "", Step::Done, "");
                let mut text = "signed out, all roles have ended".to_owned();
                if self.journal.record(entry).is_err() {
                    text.push_str(UNRECORDED);
                }
                Ok(done(text))
            }
            Command::Activate { role, minutes } => self.activate(caller, &role, minutes),
            Command::Status { cube } => self.look(&["status", name(&cube)?]),
            Command::Output { cube, last } => {
                let last = last.min(MOST_LINES).to_string();
                self.look(&["output", name(&cube)?, &last])
            }
            Command::TrustedKeys => self.look(&["trusted"]),
            Command::Connections => self.look(&["connections"]),
            Command::ConnectionLog { cube } => self.look(&["connection-log", name(&cube)?]),
            Command::Kms => self.look(&["kms"]),
            Command::KmsCertificate => self.look(&["kms-certificate"]),
            Command::Volumes => self.look(&["volumes"]),
            Command::Server => self.look(&["server"]),
            Command::Audit { last } => {
                let last = usize::try_from(last.min(1000)).unwrap_or(1000);
                Ok(done(views::audit(&self.journal.read(last)?)))
            }
            Command::Order { order } => self.order(&order),
            Command::Preview { order } => self.preview(caller, order),
            Command::Execute {
                preview,
                order,
                digest,
                proof,
            } => self.execute(caller, &preview, &order, &digest, proof.as_deref()),
        }
    }

    fn activate(&self, caller: &Caller<'_>, role: &str, minutes: u32) -> Result<Reply, Failure> {
        let role = Role::parse(role)
            .ok_or_else(|| Failure::new(ErrorCode::Invalid, "there is no such role"))?;
        // Tried first on nothing: a refused activation must not be recorded as
        // done, and an unrecorded one must not take effect.
        Activations::default().activate(role, &caller.held, minutes)?;
        let detail = format!("for {minutes} min");
        self.journal
            .record(caller.event("activate-role", role.name(), Step::Done, &detail))?;
        let mut state = self.state();
        let roles = state.roles.entry(caller.name.to_owned()).or_default();
        roles.activate(role, &caller.held, minutes)?;
        let text = format!("the role {} is active for {minutes} min", role.name());
        Ok(done(text))
    }

    fn look(&self, words: &[&str]) -> Result<Reply, Failure> {
        let Outcome { code, text } = self.executor.run(words, &[])?;
        Ok(Reply::Result { code, text })
    }

    pub(crate) fn active(&self, caller: &Caller<'_>) -> Vec<Role> {
        let state = self.state();
        let roles = state.roles.get(caller.name);
        roles.map_or_else(Vec::new, |roles| roles.active(&caller.held))
    }

    pub(crate) fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }
}

impl Caller<'_> {
    pub(crate) fn event(&self, action: &str, target: &str, step: Step, detail: &str) -> Entry {
        event(self.account.name.as_str(), action, target, step, detail)
    }
}

/// A panic in another thread leaves the state usable: every change to it is a
/// single step.
pub(crate) fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

fn done(text: String) -> Reply {
    Reply::Result { code: 0, text }
}

fn event(actor: &str, action: &str, target: &str, step: Step, detail: &str) -> Entry {
    Entry {
        actor: actor.to_owned(),
        action: action.to_owned(),
        target: target.to_owned(),
        order: String::new(),
        step,
        detail: detail.to_owned(),
    }
}
