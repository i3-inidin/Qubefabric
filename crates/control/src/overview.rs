//! What a user interface arranges itself, as data instead of text.

use qf_access::Role;
use qf_audit::Journal;
use qf_login::Factor;
use qf_protocol::Reply;
use qf_types::{ErrorCode, Failure, OrFail};
use serde_json::{Value, json};

use crate::control::{Caller, Control};
use crate::orders::{Executor, Outcome};

impl<E: Executor, J: Journal> Control<E, J> {
    /// Everything at a glance: `me` is described here, `server` by the helper.
    pub(crate) fn overview(&self, caller: &Caller<'_>) -> Result<Reply, Failure> {
        let server = self.data(&["overview"])?;
        let external = self.voucher(&caller.account)?;
        let state = self.state();
        let active = state.roles.get(caller.name);
        let roles: Vec<Value> = caller
            .held
            .iter()
            .map(|&role: &Role| {
                let minutes = active.and_then(|active| active.minutes_left(role));
                json!({ "name": role.name(), "minutesLeft": minutes })
            })
            .collect();
        let used = match &caller.session.factor {
            Factor::Key(_) | Factor::External(_) => None,
            Factor::Passkey(id) => Some(id),
        };
        let passkeys = caller.account.passkeys.iter();
        let passkeys: Vec<Value> = passkeys
            .map(|passkey| {
                json!({
                    "name": passkey.name,
                    "synced": passkey.synced,
                    "inUse": used == Some(&passkey.id),
                })
            })
            .collect();
        let me = json!({
            "account": caller.account.name.as_str(),
            "key": caller.account.key_name(),
            "external": external,
            "minutesLeft": caller.session.minutes_left(),
            "roles": roles,
            "passkeys": passkeys,
        });
        drop(state);
        Ok(Reply::Data {
            data: json!({ "me": me, "server": server }),
        })
    }

    /// The latest entries of the audit with a text, the newest first.
    pub(crate) fn entries(&self, last: u32, find: &str) -> Result<Reply, Failure> {
        let last = usize::try_from(last.min(1000)).unwrap_or(1000);
        let mut reading = self.journal.search(last, find)?;
        reading.lines.reverse();
        let data = serde_json::to_value(&reading).or_fail(ErrorCode::Invalid, "audit")?;
        Ok(Reply::Data { data })
    }

    /// An answer of the helper that is data.
    pub(crate) fn data(&self, words: &[&str]) -> Result<Value, Failure> {
        let Outcome { code, text } = self.executor.run(words, &[])?;
        if code != 0 {
            return Err(Failure::new(ErrorCode::Invalid, text));
        }
        serde_json::from_str(&text).or_fail(ErrorCode::UnknownOutcome, "answer of the helper")
    }
}
