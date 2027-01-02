//! Answers the messages of clients.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, MutexGuard, PoisonError};

use qf_access::Role;
use qf_approval::Activations;
use qf_audit::{Entry, Journal, Step};
use qf_login::{Account, Accounts, Session, Sessions};
use qf_protocol::{Command, Message, Reply, request_content};
use qf_types::{ErrorCode, Failure, OrFail};

use crate::enter::Entrance;
use crate::orders::{Executor, Outcome, name};
use crate::previews::Previews;
use crate::views;

/// Most lines of the output of a Cube in one answer.
const MOST_LINES: u32 = 5000;
/// Added to an answer if the audit has a gap.
pub(crate) const UNRECORDED: &str = "\nWARNING: this could not be recorded in the audit";

/// The service behind all user interfaces.
pub struct Control<E, J> {
    pub(crate) accounts: Box<dyn Accounts>,
    pub(crate) executor: E,
    pub(crate) journal: J,
    pub(crate) state: Mutex<State>,
}

#[derive(Default)]
pub(crate) struct State {
    pub(crate) sessions: Sessions,
    pub(crate) roles: HashMap<String, Activations>,
    pub(crate) entrance: Entrance,
    pub(crate) previews: Previews,
    /// Targets of orders that are being carried out.
    pub(crate) busy: HashSet<String>,
    /// Who has used which virtual machine: session and Cube.
    pub(crate) machines: HashSet<(String, String)>,
}

/// The person behind a request.
pub(crate) struct Caller<'a> {
    /// Name of the session.
    pub(crate) name: &'a str,
    pub(crate) session: Session,
    pub(crate) account: Account,
    pub(crate) held: Vec<Role>,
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
            Message::Begin => self.begin(),
            Message::SignInWithPasskey {
                challenge,
                session_key,
                proof,
            } => self.sign_in_with_passkey(challenge, session_key, proof),
            Message::External => self.external(),
            Message::SignInExternal {
                challenge,
                session_key,
                voucher,
            } => self.sign_in_external(challenge, session_key, voucher),
            Message::Invitation { code } => self.invited(code),
            Message::Enroll { code, made } => self.enroll(code, made),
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
        let account = match self.accounts.find(&session.account) {
            Err(failure) if failure.code() == ErrorCode::Denied => {
                self.state().sessions.close(name);
                let text = format!("{failure}, please sign in again");
                return Err(Failure::new(ErrorCode::Denied, text));
            }
            account => account?,
        };
        if !account.has(&session.factor) {
            self.state().sessions.close(name);
            let text = "the key or passkey of this session was removed, please sign in again";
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
                Ok(done(views::account(caller, active)))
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
            Command::EndRole { role } => self.end_role(caller, role.as_deref()),
            Command::Status { cube } => self.look(&["status", name(&cube)?]),
            Command::Manifest { cube } => self.look(&["manifest", name(&cube)?]),
            Command::Output { cube, last, find } => {
                let last = last.min(MOST_LINES).to_string();
                self.look(&["output", name(&cube)?, &last, &find])
            }
            Command::Commands { cube, last } => {
                let last = last.min(MOST_LINES).to_string();
                self.look(&["commands", name(&cube)?, &last])
            }
            Command::Care { cube, data: false } => self.look(&["care", name(&cube)?]),
            Command::Care { cube, data: true } => self.look(&["care", name(&cube)?, "data"]),
            Command::TrustedKeys => self.look(&["trusted"]),
            Command::Connections => self.look(&["connections"]),
            Command::Sites => self.look(&["sites"]),
            Command::Internet => self.look(&["internet"]),
            Command::ConnectionLog { cube } => self.look(&["connection-log", name(&cube)?]),
            Command::External => self.look(&["external"]),
            Command::Screen { cube, seen, wait } => self.screen(&cube, &seen, wait),
            Command::Press { cube, acts } => self.press(caller, &cube, &acts),
            command @ (Command::Assistant { .. }
            | Command::Ask { .. }
            | Command::CancelAnswer
            | Command::ForgetAnswers) => self.assist(caller, &command),
            Command::Kms => self.look(&["kms"]),
            Command::KmsCertificate => self.look(&["kms-certificate"]),
            Command::Volumes => self.look(&["volumes"]),
            Command::Secrets => self.look(&["secrets"]),
            Command::Images => self.look(&["images"]),
            Command::Alerts => self.look(&["alerts"]),
            Command::Backups => self.look(&["backups"]),
            Command::BackupList => {
                let data = self.data(&["backups", "data"])?;
                Ok(Reply::Data { data })
            }
            Command::Storage => {
                let data = self.data(&["storage"])?;
                Ok(Reply::Data { data })
            }
            Command::Spaces => self.look(&["spaces"]),
            Command::Updates => self.look(&["updates"]),
            Command::Server => self.look(&["server"]),
            Command::Overview => self.overview(caller),
            Command::Image { folder } => {
                let data = self.data(&["image", &folder])?;
                Ok(Reply::Data { data })
            }
            Command::Suggest { image, name } => {
                let data = self.data(&["suggest", &image, &name])?;
                Ok(Reply::Data { data })
            }
            Command::Usage { cube } => {
                let data = match &cube {
                    Some(cube) => self.data(&["usage", name(cube)?])?,
                    None => self.data(&["usage"])?,
                };
                Ok(Reply::Data { data })
            }
            Command::Entries { last, find } => self.entries(last, &find),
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
            } => self.execute(caller, &preview, &order, &digest, proof.as_ref()),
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

    fn end_role(&self, caller: &Caller<'_>, role: Option<&str>) -> Result<Reply, Failure> {
        let parsed = role.map(|role| {
            let role = Role::parse(role);
            role.ok_or_else(|| Failure::new(ErrorCode::Invalid, "there is no such role"))
        });
        let parsed = parsed.transpose()?;
        if let Some(roles) = self.state().roles.get_mut(caller.name) {
            roles.end(parsed);
        }
        let mut text = role.map_or_else(
            || "all roles have ended".to_owned(),
            |role| format!("the role {role} has ended"),
        );
        // Giving up rights must always be possible, recorded or not.
        let entry = caller.event("end-role", role.unwrap_or("all"), Step::Done, "");
        if self.journal.record(entry).is_err() {
            text.push_str(UNRECORDED);
        }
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

pub(crate) fn event(actor: &str, action: &str, target: &str, step: Step, detail: &str) -> Entry {
    Entry {
        actor: actor.to_owned(),
        action: action.to_owned(),
        target: target.to_owned(),
        order: String::new(),
        step,
        detail: detail.to_owned(),
    }
}
