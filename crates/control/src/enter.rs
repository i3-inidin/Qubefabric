//! How people get in: signing in, passkeys and invitations for them.

use std::time::{Duration, Instant};

use qf_audit::{Journal, Step};
use qf_crypto::{BrowserKey, PublicKey, Purpose, random_name};
use qf_login::{Account, Factor, LONGEST_MINUTES, Passkey, SessionKey};
use qf_protocol::{
    Assertion, ORIGIN, Proof, Registration, Reply, WEB_PORT, open_origin, passkey_content,
    sign_in_content,
};
use qf_types::{ErrorCode, Failure, Id, OrFail};

use crate::control::{Caller, Control, event};
use crate::orders::{Executor, Outcome};

/// How long a person may look for their device.
const LIFETIME: Duration = Duration::from_secs(10 * 60);
const MOST: usize = 256;
/// Failed sign-ins are recorded at most this often, with their number.
/// Otherwise anybody could fill the disk with them.
const REFUSAL_INTERVAL: Duration = Duration::from_secs(10);

/// Lets one person add one passkey.
#[derive(Clone)]
pub(crate) struct Invitation {
    code: String,
    account: Id,
    name: String,
    until: Instant,
    /// How the person had signed in who ordered it.
    factor: Factor,
}

/// What is needed for getting in.
#[derive(Default)]
pub(crate) struct Entrance {
    challenges: Vec<(String, Instant)>,
    invitations: Vec<Invitation>,
    refusals: u64,
    refusal_recorded: Option<Instant>,
}

fn outdated() -> Failure {
    let text = "this invitation is not valid any more, see: qf passkey add";
    Failure::new(ErrorCode::Denied, text)
}

impl<E: Executor, J: Journal> Control<E, J> {
    /// Signs in with the personal key.
    pub(crate) fn sign_in(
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
        let proof = Proof::Key(signature.to_vec());
        let key = PublicKey::from_raw(key).map(SessionKey::Strong);
        self.admit(found, &content, &proof, key)
    }

    /// Hands out a random number for one attempt with a passkey.
    pub(crate) fn begin(&self) -> Result<Reply, Failure> {
        let challenge = random_name()?;
        let now = Instant::now();
        let mut state = self.state();
        let open = &mut state.entrance.challenges;
        open.retain(|(_, until)| *until > now);
        if open.len() >= MOST {
            // Nobody can lock others out: the oldest one makes room.
            open.remove(0);
        }
        open.push((challenge.clone(), now + LIFETIME));
        Ok(Reply::Challenge { challenge })
    }

    /// Whether this random number was handed out for an attempt. It is used up then.
    pub(crate) fn takes(&self, challenge: &str) -> bool {
        let mut state = self.state();
        let open = &mut state.entrance.challenges;
        let now = Instant::now();
        let place = open
            .iter()
            .position(|(other, until)| other == challenge && *until > now);
        place.map(|place| open.remove(place)).is_some()
    }

    /// Signs in with a passkey.
    pub(crate) fn sign_in_with_passkey(
        &self,
        challenge: &str,
        key: &[u8],
        proof: &Assertion,
    ) -> Result<Reply, Failure> {
        let content = passkey_content(challenge, key);
        let found = if self.takes(challenge) {
            self.accounts.owner(&proof.id)
        } else {
            Err(Failure::new(ErrorCode::Denied, "unknown attempt"))
        };
        let key = BrowserKey::from_der(key).map(SessionKey::Browser);
        self.admit(found, &content, &Proof::Passkey(proof.clone()), key)
    }

    fn admit(
        &self,
        found: Result<Account, Failure>,
        content: &[u8],
        proof: &Proof,
        key: Result<SessionKey, Failure>,
    ) -> Result<Reply, Failure> {
        if let Err(failure) = &found
            && failure.code() != ErrorCode::Denied
        {
            // A fault of the server. It says nothing about any account.
            return Err(failure.clone());
        }
        let opened = found.and_then(|account| {
            let factor = account.verify(Purpose::SignIn, content, proof);
            let factor = factor.ok_or_else(|| Failure::new(ErrorCode::Denied, "wrong key"))?;
            let minutes = LONGEST_MINUTES;
            let mut state = self.state();
            let session = state
                .sessions
                .open(&account, factor.clone(), key?, minutes)?;
            Ok((account, factor, session))
        });
        let Ok((account, factor, session)) = opened else {
            self.count_refusal();
            // Does not say why: that would reveal which accounts exist.
            return Err(Failure::new(ErrorCode::Denied, "sign-in refused"));
        };
        let detail = match factor {
            Factor::Passkey(_) => "with a passkey",
            Factor::Key(_) | Factor::External(_) => "",
        };
        self.welcome(&account, session, detail, LONGEST_MINUTES)
    }

    /// Records that somebody has signed in. Otherwise they are not.
    pub(crate) fn welcome(
        &self,
        account: &Account,
        session: String,
        detail: &str,
        minutes: u64,
    ) -> Result<Reply, Failure> {
        let entry = event(account.name.as_str(), "sign-in", "", Step::Done, detail);
        if let Err(failure) = self.journal.record(entry) {
            self.state().sessions.close(&session);
            return Err(failure);
        }
        Ok(Reply::SignedIn { session, minutes })
    }

    pub(crate) fn count_refusal(&self) {
        let mut state = self.state();
        let entrance = &mut state.entrance;
        entrance.refusals += 1;
        let recently = |at: Instant| at.elapsed() < REFUSAL_INTERVAL;
        if entrance.refusal_recorded.is_some_and(recently) {
            return;
        }
        entrance.refusal_recorded = Some(Instant::now());
        let count = std::mem::take(&mut entrance.refusals);
        drop(state);
        let detail = format!("{count} since the last such entry");
        let entry = event("unknown", "sign-in", "", Step::Refused, &detail);
        // Nobody was let in, so a missing entry opens nothing.
        let _ = self.journal.record(entry);
    }

    /// Creates an invitation. Its code only goes to the person, never to the
    /// audit.
    pub(crate) fn invite(&self, caller: &Caller<'_>, name: &str) -> Result<Outcome, Failure> {
        let address = self.accounts.address()?;
        let code = random_name()?;
        let now = Instant::now();
        let mut state = self.state();
        let open = &mut state.entrance.invitations;
        open.retain(|one| one.until > now && one.account != caller.account.name);
        open.push(Invitation {
            code: code.clone(),
            account: caller.account.name.clone(),
            name: name.to_owned(),
            until: now + LIFETIME,
            factor: caller.session.factor.clone(),
        });
        let (origin, more) = match address {
            Some(name) => (open_origin(&name), String::new()),
            None => (
                ORIGIN.to_owned(),
                format!(
                    "\n\nIf the browser is on another computer, keep this running there first:\n\n  \
                     ssh -L {WEB_PORT}:localhost:{WEB_PORT} <this server>"
                ),
            ),
        };
        let text = format!(
            "Open this address in the browser within {} minutes:\n\n  {origin}/#invite={code}{more}",
            LIFETIME.as_secs() / 60
        );
        Ok(Outcome { code: 0, text })
    }

    fn invitation(&self, code: &str) -> Result<Invitation, Failure> {
        let state = self.state();
        let now = Instant::now();
        let mut open = state.entrance.invitations.iter();
        let found = open.find(|one| one.code == code && one.until > now);
        let found = found.cloned().ok_or_else(outdated)?;
        drop(state);
        // Whoever lost their key or passkey in the meantime does not get in this
        // way either.
        if self.accounts.find(&found.account)?.has(&found.factor) {
            return Ok(found);
        }
        Err(outdated())
    }

    /// Says what an invitation is for.
    pub(crate) fn invited(&self, code: &str) -> Result<Reply, Failure> {
        let Invitation { account, name, .. } = self.invitation(code)?;
        let account = account.to_string();
        Ok(Reply::Invited { account, name })
    }

    /// Adds the passkey of an invitation.
    pub(crate) fn enroll(&self, code: &str, made: &Registration) -> Result<Reply, Failure> {
        let Invitation { account, name, .. } = self.invitation(code)?;
        let address = self.accounts.address()?;
        let passkey = Passkey::register(&name, made, code.as_bytes(), address.as_deref())?;
        // Used up from here on, whatever comes of it.
        self.state()
            .entrance
            .invitations
            .retain(|one| one.code != code);
        let entry = |step, detail: &str| {
            let target = format!("passkey {name}");
            event(account.as_str(), "add-passkey", &target, step, detail)
        };
        self.journal.record(entry(Step::Confirmed, ""))?;
        let input = serde_json::to_vec(&passkey).or_fail(ErrorCode::Invalid, "passkey")?;
        let result = self
            .executor
            .run(&["passkey-add", account.as_str()], &input);
        let (step, detail) = match &result {
            Ok(Outcome { code: 0, .. }) => (Step::Done, String::new()),
            Ok(Outcome { text, .. }) => (Step::Failed, text.clone()),
            Err(failure) => (Step::Unclear, failure.to_string()),
        };
        // The passkey exists already, so a gap cannot be avoided any more.
        let _ = self.journal.record(entry(step, &detail));
        let Outcome { code, text } = result?;
        Ok(Reply::Result { code, text })
    }
}
