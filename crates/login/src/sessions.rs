//! Sessions: a signed-in person at one place for a limited time.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use qf_crypto::{BrowserKey, Fingerprint, PublicKey, Purpose, random_name};
use qf_types::{ErrorCode, Failure, Id};

use crate::accounts::Account;

/// A session ends after a working day at the latest.
pub const LONGEST_MINUTES: u64 = 8 * 60;
const MOST: usize = 64;

/// What somebody has proven themselves with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Factor {
    /// The personal key of this name.
    Key(Fingerprint),
    /// The passkey of this name.
    Passkey(Vec<u8>),
    /// What an identity service says. This is the name there.
    External(String),
}

/// The key of a session.
#[derive(Debug, Clone)]
pub enum SessionKey {
    /// Of the command line.
    Strong(PublicKey),
    /// Of a browser, which does not offer anything stronger yet.
    Browser(BrowserKey),
}

impl SessionKey {
    fn verify(&self, content: &[u8], signature: &[u8]) -> bool {
        let purpose = Purpose::Request;
        match self {
            Self::Strong(key) => key.verify(purpose, content, signature),
            Self::Browser(key) => key.verify(&purpose.message(content), signature),
        }
    }
}

/// A signed-in person.
#[derive(Debug, Clone)]
pub struct Session {
    /// Name of the account.
    pub account: Id,
    /// What was used for signing in.
    pub factor: Factor,
    /// Every request must be signed with this key. It exists only where the
    /// person has signed in, so a stolen session name is worthless.
    key: SessionKey,
    ends: Instant,
}

impl Session {
    /// Minutes until the session ends.
    #[must_use]
    pub fn minutes_left(&self) -> u64 {
        let left = self.ends.saturating_duration_since(Instant::now());
        left.as_secs().div_ceil(60)
    }
}

/// All sessions. They are kept in memory only: a restart ends every one.
#[derive(Debug, Default)]
pub struct Sessions(HashMap<String, Session>);

impl Sessions {
    /// Opens a session for somebody who has just proven themselves.
    ///
    /// # Errors
    ///
    /// `Exhausted` if there are too many.
    pub fn open(
        &mut self,
        account: &Account,
        factor: Factor,
        key: SessionKey,
        minutes: u64,
    ) -> Result<String, Failure> {
        let now = Instant::now();
        self.0.retain(|_, session| session.ends > now);
        if self.0.len() >= MOST {
            return Err(Failure::new(ErrorCode::Exhausted, "too many sessions"));
        }
        let name = random_name()?;
        let session = Session {
            account: account.name.clone(),
            factor,
            key,
            ends: now + Duration::from_secs(minutes.min(LONGEST_MINUTES) * 60),
        };
        self.0.insert(name.clone(), session);
        Ok(name)
    }

    /// Finds the session that has signed this content.
    ///
    /// # Errors
    ///
    /// `Denied` if there is none, if it has ended or if the signature is wrong.
    pub fn verify(&self, name: &str, content: &[u8], signature: &[u8]) -> Result<Session, Failure> {
        self.0
            .get(name)
            .filter(|session| session.ends > Instant::now())
            .filter(|session| session.key.verify(content, signature))
            .cloned()
            .ok_or_else(|| Failure::new(ErrorCode::Denied, "please sign in: qf login"))
    }

    /// Ends a session at once.
    pub fn close(&mut self, name: &str) {
        self.0.remove(name);
    }
}
