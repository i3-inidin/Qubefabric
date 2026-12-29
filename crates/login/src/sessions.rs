//! Sessions: a signed-in person at one place for a limited time.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use qf_crypto::{Fingerprint, PublicKey, Purpose, random_name};
use qf_types::{ErrorCode, Failure, Id};

use crate::accounts::Account;

/// A session ends after a working day at the latest.
pub const LONGEST_MINUTES: u64 = 8 * 60;
const MOST: usize = 64;

/// A signed-in person.
#[derive(Debug, Clone)]
pub struct Session {
    /// Name of the account.
    pub account: Id,
    /// The personal key used for signing in.
    pub personal_key: Fingerprint,
    /// Every request must be signed with this key. It exists only where the
    /// person has signed in, so a stolen session name is worthless.
    key: PublicKey,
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
    /// Opens a session if the personal key has signed exactly this content.
    ///
    /// # Errors
    ///
    /// `Denied` for a wrong signature.
    pub fn open(
        &mut self,
        account: &Account,
        key: PublicKey,
        content: &[u8],
        signature: &[u8],
    ) -> Result<String, Failure> {
        if !account.key.verify(Purpose::SignIn, content, signature) {
            return Err(Failure::new(ErrorCode::Denied, "wrong key"));
        }
        let now = Instant::now();
        self.0.retain(|_, session| session.ends > now);
        if self.0.len() >= MOST {
            return Err(Failure::new(ErrorCode::Exhausted, "too many sessions"));
        }
        let name = random_name()?;
        let session = Session {
            account: account.name.clone(),
            personal_key: account.key.fingerprint(),
            key,
            ends: now + Duration::from_secs(LONGEST_MINUTES * 60),
        };
        self.0.insert(name.clone(), session);
        Ok(name)
    }

    /// Finds the session that has signed this content.
    ///
    /// # Errors
    ///
    /// `Denied` if there is none, if it has ended or if the signature is wrong.
    pub fn verify(
        &self,
        name: &str,
        content: &[u8],
        signature: &[u8],
    ) -> Result<Session, Failure> {
        self.0
            .get(name)
            .filter(|session| session.ends > Instant::now())
            .filter(|session| session.key.verify(Purpose::Request, content, signature))
            .cloned()
            .ok_or_else(|| Failure::new(ErrorCode::Denied, "please sign in: qf login"))
    }

    /// Ends a session at once.
    pub fn close(&mut self, name: &str) {
        self.0.remove(name);
    }
}
