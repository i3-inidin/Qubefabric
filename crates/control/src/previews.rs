//! Previews that wait for a decision, and the answers to those decided.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use qf_crypto::random_name;
use qf_protocol::{Order, Preview, Reply};
use qf_types::{ErrorCode, Failure};

/// How long a person may think, and how long an answer can be asked for again.
const LIFETIME: Duration = Duration::from_secs(10 * 60);
const MOST: usize = 256;

struct Kept {
    session: String,
    order: Order,
    preview: Preview,
    until: Instant,
    progress: Progress,
}

/// How far an order has come.
#[derive(Clone)]
pub enum Progress {
    /// Waiting for a decision.
    Open,
    /// Confirmed and being carried out.
    Running,
    /// Carried out with this result.
    Finished(Reply),
}

/// What became of a preview.
pub enum Found {
    /// It is waiting for a decision.
    Open(Preview),
    /// It was carried out with this result.
    Finished(Reply),
}

/// All previews of the last minutes.
#[derive(Default)]
pub struct Previews(HashMap<String, Kept>);

impl Previews {
    /// Keeps a new preview and gives it a name.
    pub fn add(
        &mut self,
        session: &str,
        order: Order,
        mut preview: Preview,
    ) -> Result<Preview, Failure> {
        let now = Instant::now();
        self.0
            .retain(|_, kept| kept.until > now || matches!(kept.progress, Progress::Running));
        if self.0.len() >= MOST {
            let text = "too many open previews, try again in a few minutes";
            return Err(Failure::new(ErrorCode::Exhausted, text));
        }
        preview.name = random_name()?;
        // Short enough to be copied, still impossible to guess.
        preview.name.truncate(32);
        let kept = Kept {
            session: session.to_owned(),
            order,
            preview: preview.clone(),
            until: now + LIFETIME,
            progress: Progress::Open,
        };
        self.0.insert(preview.name.clone(), kept);
        Ok(preview)
    }

    /// Finds a preview of this session for exactly this order.
    pub fn find(&self, name: &str, session: &str, order: &Order) -> Result<Found, Failure> {
        let kept = self
            .0
            .get(name)
            .filter(|kept| kept.session == session && kept.until > Instant::now())
            .ok_or_else(|| Failure::new(ErrorCode::Stale, "this preview is no longer valid"))?;
        if kept.order != *order {
            let text = "the order differs from its preview";
            return Err(Failure::new(ErrorCode::Denied, text));
        }
        match &kept.progress {
            Progress::Open => Ok(Found::Open(kept.preview.clone())),
            Progress::Finished(reply) => Ok(Found::Finished(reply.clone())),
            Progress::Running => {
                let text = "this order is already being carried out";
                Err(Failure::new(ErrorCode::Conflict, text))
            }
        }
    }

    /// How far the order of this name has come, if it is still known.
    pub fn progress(&self, name: &str) -> Option<Progress> {
        self.0.get(name).map(|kept| kept.progress.clone())
    }

    /// Uses the preview up. Returns whether this was the first time.
    pub fn begin(&mut self, name: &str) -> bool {
        match self.0.get_mut(name) {
            Some(kept) if matches!(kept.progress, Progress::Open) => {
                kept.progress = Progress::Running;
                true
            }
            _ => false,
        }
    }

    /// The order did not get as far as taking effect. It can be decided again.
    pub fn reopen(&mut self, name: &str) {
        if let Some(kept) = self.0.get_mut(name) {
            kept.progress = Progress::Open;
        }
    }

    /// Keeps the answer, in case it got lost on its way to the person.
    pub fn finish(&mut self, name: &str, reply: &Reply) {
        if let Some(kept) = self.0.get_mut(name) {
            kept.progress = Progress::Finished(reply.clone());
            kept.until = Instant::now() + LIFETIME;
        }
    }
}
