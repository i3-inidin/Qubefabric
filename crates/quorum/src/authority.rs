//! The local authority of a single server.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use qf_capability::{Grant, LIFETIME, Sheet};
use qf_crypto::{SigningKey, random_name};
use qf_service::{store, uptime};
use qf_types::{ErrorCode, Failure, Id, OrFail};
use serde::{Deserialize, Serialize};

use crate::standing::Standing;
use crate::state::{Change, State};

const FILE: &str = "state.json";

/// A number outside of the disk that can only go up.
pub trait Counter: Send {
    /// The current value.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be read.
    fn value(&mut self) -> Result<u64, Failure>;

    /// Goes up by one and returns the new value.
    ///
    /// # Errors
    ///
    /// Fails if it is unclear whether it went up.
    fn increment(&mut self) -> Result<u64, Failure>;
}

/// Confirms the state of this server and every change to it.
pub struct Authority {
    file: PathBuf,
    counter: Option<Box<dyn Counter>>,
    /// Empty until the file was compared with the counter.
    confirmed: Option<Stored>,
}

/// The file. `count` is what the counter must say.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Stored {
    count: Option<u64>,
    /// Secret key of this authority. It belongs to the name of the server.
    key: String,
    state: State,
}

/// Whether the state in this folder needs a counter. For a removal that cannot
/// find the counter any more.
#[must_use]
pub fn relies_on_counter(folder: &Path) -> bool {
    fs::read(folder.join(FILE))
        .ok()
        .and_then(|data| serde_json::from_slice::<Stored>(&data).ok())
        .is_some_and(|stored| stored.count.is_some())
}

impl Authority {
    /// Uses the state in this folder and, if there is one, a counter.
    #[must_use]
    pub fn new(folder: &Path, counter: Option<Box<dyn Counter>>) -> Self {
        Self {
            file: folder.join(FILE),
            counter,
            confirmed: None,
        }
    }

    /// The confirmed state.
    ///
    /// # Errors
    ///
    /// `Stale` if the file is older than the last confirmed state. Nothing in
    /// it can be relied on then.
    pub fn state(&mut self) -> Result<&State, Failure> {
        self.confirm().map(|stored| &stored.state)
    }

    /// Compares the file with the counter once more and signs the result.
    ///
    /// # Errors
    ///
    /// As with [`Authority::state`], or if nobody administers this server yet.
    pub fn standing(&mut self) -> Result<Standing, Failure> {
        self.confirmed = None;
        let stored = self.confirm()?;
        if stored.state.epoch == 0 {
            // There is no key yet either. This names the reason.
            return Standing::sign(&stored.state, &SigningKey::generate()?);
        }
        Standing::sign(&stored.state, &SigningKey::from_pem(stored.key.as_bytes())?)
    }

    /// Says which connections one run of a service may use at this moment, after
    /// comparing the file with the counter once more. `identity` is the checksum
    /// of the identity of that run.
    ///
    /// # Errors
    ///
    /// As with [`Authority::state`], or if nobody administers this server yet.
    pub fn sheet(&mut self, service: &Id, identity: &str) -> Result<Sheet, Failure> {
        self.confirmed = None;
        let stored = self.confirm()?;
        let state = &stored.state;
        if state.epoch == 0 {
            return Err(nobody());
        }
        let key = SigningKey::from_pem(stored.key.as_bytes())?;
        let authority = String::from_utf8(key.public()?.to_pem()?);
        let now = uptime()?;
        let ways = state.ways();
        let outgoing = ways
            .iter()
            .filter(|rule| rule.from == *service)
            .map(|rule| Grant::sign(rule, identity, state.revision, now, &key));
        // Only the gateway needs to know where Cubes may go and what is open.
        let (exits, entries) = if service.is_internet() {
            (state.exits.clone(), state.doors())
        } else {
            (Vec::new(), Vec::new())
        };
        Ok(Sheet {
            host: state.host.clone(),
            epoch: state.epoch,
            authority: authority.or_fail(ErrorCode::Invalid, "key")?,
            revision: state.revision,
            until: now + LIFETIME,
            outgoing: outgoing.collect::<Result<_, _>>()?,
            incoming: ways
                .iter()
                .filter(|rule| rule.to == *service)
                .cloned()
                .collect(),
            exits,
            entries,
        })
    }

    /// Changes the state. On return the change survives a power failure.
    ///
    /// # Errors
    ///
    /// Fails without any effect if the change is not possible.
    /// `UnknownOutcome` means that the state must be read again.
    pub fn change(&mut self, change: Change) -> Result<&State, Failure> {
        let starting_over = matches!(change, Change::StartOver(_));
        let (mut previous, bound) = match self.confirm() {
            Ok(stored) => (stored.clone(), stored.count.is_some()),
            // The way out of a state that cannot be confirmed any more. As it
            // is unknown what was in force, this is a new server for others.
            Err(_) if starting_over => (Stored::default(), false),
            Err(failure) => return Err(failure),
        };
        if previous.state.host.is_empty() {
            let pem = String::from_utf8(SigningKey::generate()?.to_pem()?);
            previous.key = pem.or_fail(ErrorCode::Invalid, "key")?;
            previous.state.host = random_name()?;
        }
        let mut state = previous.state.after(change)?;
        let counter = self.counter.as_mut();
        let mut counter = counter.filter(|_| bound || starting_over);
        let count = match &mut counter {
            Some(counter) => Some(counter.value()? + 1),
            None => None,
        };
        state.protected = count.is_some();
        // First the file, then the counter. If the power fails in between, the
        // file is exactly one ahead, and `confirm` completes the change.
        self.confirmed = None;
        let key = previous.key;
        let stored = Stored { count, key, state };
        self.write(&stored)?;
        if let Some(counter) = self.counter.as_mut().filter(|_| count.is_some()) {
            let value = counter
                .increment()
                .map_err(|failure| Failure::new(ErrorCode::UnknownOutcome, failure.to_string()))?;
            if Some(value) != count {
                return Err(stale());
            }
        }
        Ok(&self.confirmed.insert(stored).state)
    }

    fn confirm(&mut self) -> Result<&Stored, Failure> {
        let stored = match self.confirmed.take() {
            Some(stored) => stored,
            None => self.load()?,
        };
        Ok(self.confirmed.insert(stored))
    }

    /// Reads the file and compares it with the counter.
    fn load(&mut self) -> Result<Stored, Failure> {
        let what = "cannot read the state of this server";
        let data = match fs::read(&self.file) {
            // Without accounts nobody gets in, so this opens nothing.
            Err(error) if error.kind() == io::ErrorKind::NotFound => return self.empty(),
            data => data.or_fail(ErrorCode::Unavailable, what)?,
        };
        let stored: Stored = serde_json::from_slice(&data).or_fail(ErrorCode::Unavailable, what)?;
        let Some(count) = stored.count else {
            return Ok(stored);
        };
        let counter = self.counter.as_mut().ok_or_else(|| {
            let text = "the counter in the security chip that protects this server is missing. \
                        Nobody can tell whether its state is the last one, so nothing in it is \
                        used. As root, see: qf-setup start-over";
            Failure::new(ErrorCode::Stale, text)
        })?;
        let value = counter.value()?;
        if count == value || (count == value + 1 && counter.increment()? == count) {
            return Ok(stored);
        }
        Err(stale())
    }

    fn empty(&mut self) -> Result<Stored, Failure> {
        let count = match &mut self.counter {
            Some(counter) => Some(counter.value()?),
            None => None,
        };
        let state = State {
            protected: count.is_some(),
            ..State::default()
        };
        let key = String::new();
        Ok(Stored { count, key, state })
    }

    fn write(&self, stored: &Stored) -> Result<(), Failure> {
        let what = "cannot store the state of this server";
        let data = serde_json::to_vec_pretty(stored).or_fail(ErrorCode::Invalid, what)?;
        store(&self.file, &data).or_fail(ErrorCode::Unavailable, what)
    }
}

/// The answer as long as there is no administrator.
pub(crate) fn nobody() -> Failure {
    let text = "nobody administers this server yet, see: qf-setup";
    Failure::new(ErrorCode::Denied, text)
}

fn stale() -> Failure {
    let text = "the state of this server is not the last confirmed one, for example because a \
                backup was restored. Removed accounts and keys could be valid again, so nothing \
                in it is used. As root, see: qf-setup start-over";
    Failure::new(ErrorCode::Stale, text)
}
