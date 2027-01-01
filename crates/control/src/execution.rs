//! From the preview to the effect.

use std::sync::Mutex;

use qf_access::authorize;
use qf_audit::{Entry, Journal, Step};
use qf_crypto::Purpose;
use qf_protocol::{Order, Preview, Proof, Reply};
use qf_types::{ErrorCode, Failure};

use crate::control::{Caller, Control, State, UNRECORDED, lock};
use crate::orders::{Checked, Described, Executor, Outcome};
use crate::previews::Found;

impl<E: Executor, J: Journal> Control<E, J> {
    /// Shows what an order would do.
    pub(crate) fn preview(&self, caller: &Caller<'_>, order: Order) -> Result<Reply, Failure> {
        let checked = Checked::new(&order, caller.account.name.as_str())?;
        let rule = checked.action.rule();
        let Described { base, text } = checked.describe(&self.executor)?;
        let missing = !self.active(caller).contains(&rule.role);
        let preview = Preview {
            name: String::new(),
            text,
            base,
            missing_role: missing.then(|| rule.role.name().to_owned()),
            needs_proof: rule.fresh_proof,
        };
        let kept = self.state().previews.add(caller.name, order, preview)?;
        Ok(Reply::Preview(kept))
    }

    /// Carries out a confirmed order, at most once.
    pub(crate) fn execute(
        &self,
        caller: &Caller<'_>,
        preview: &str,
        order: &Order,
        digest: &str,
        proof: Option<&Proof>,
    ) -> Result<Reply, Failure> {
        let found = self.state().previews.find(preview, caller.name, order)?;
        let shown = match found {
            Found::Open(shown) => shown,
            Found::Finished(reply) => return Ok(reply),
        };
        let mut checked = Checked::new(order, caller.account.name.as_str())?;
        checked.bind(&shown.base);
        let checked = checked;
        let (action, target) = (checked.action, checked.target.as_str());
        let entry = |step, detail: &str| Entry {
            order: preview.to_owned(),
            ..caller.event(action.name(), target, step, detail)
        };

        let expected = shown.digest(order);
        let content = expected.as_bytes();
        let proven = match proof {
            None => false,
            Some(Proof::External(voucher)) => self.is_vouched(caller, content, voucher)?,
            Some(proof) => {
                let purpose = Purpose::Confirmation;
                caller.account.verify(purpose, content, proof).is_some()
            }
        };
        let permitted = if expected.to_string() == digest {
            authorize(action, &self.active(caller), proven)
        } else {
            let text = "the confirmation belongs to another preview";
            Err(Failure::new(ErrorCode::Denied, text))
        };
        if let Err(failure) = permitted {
            let _ = self
                .journal
                .record(entry(Step::Refused, &failure.to_string()));
            return Err(failure);
        }

        // From here on the order may take effect at any moment, and whoever asks
        // about it is told so. Looking again can take a while.
        if !self.state().previews.begin(preview) {
            let text = "this order is already being carried out";
            return Err(Failure::new(ErrorCode::Conflict, text));
        }
        let unchanged = self
            .reserve(target)
            .and_then(|busy| self.compare(&checked, &shown).map(|()| busy));
        let _busy = match unchanged {
            Ok(busy) => busy,
            Err(failure) => {
                self.state().previews.reopen(preview);
                return Err(failure);
            }
        };
        let recorded = self
            .journal
            .record(entry(Step::Confirmed, &facts(&shown.text)));
        let reply = match recorded {
            Err(failure) if !action.rule().protective => Reply::from(&failure),
            recorded => {
                let mut hidden = false;
                let outcome = if let Order::InvitePasskey { name } = order {
                    // Its answer contains a secret.
                    hidden = true;
                    self.invite(caller, name)
                } else {
                    checked.run(&self.executor)
                };
                let (step, code, mut text) = match outcome {
                    Ok(Outcome { code: 0, text }) => (Step::Done, 0, text),
                    Ok(Outcome { code, text }) => (Step::Failed, code, text),
                    Err(failure) => (Step::Unclear, 1, failure.to_string()),
                };
                let detail = match order {
                    _ if hidden => "",
                    // What it has said is in the record of the Cube.
                    Order::RunCommand { .. } => text.lines().last().unwrap_or_default(),
                    _ => text.as_str(),
                };
                let result = self.journal.record(entry(step, detail));
                if recorded.is_err() || result.is_err() {
                    text.push_str(UNRECORDED);
                }
                Reply::Result { code, text }
            }
        };
        self.state().previews.finish(preview, &reply);
        Ok(reply)
    }

    /// Makes sure that the order still means what the person has seen.
    fn compare(&self, checked: &Checked<'_>, shown: &Preview) -> Result<(), Failure> {
        if checked.is_compared_by_helper() {
            return Ok(());
        }
        let Described { base, text } = checked.describe(&self.executor)?;
        // The same effects are not enough: a right may have been withdrawn and
        // granted again in between.
        if (&base, &text) == (&shown.base, &shown.text) {
            return Ok(());
        }
        let text = "the situation has changed since the preview, please look again";
        Err(Failure::new(ErrorCode::Stale, text))
    }

    /// Keeps other orders away from this target until the guard is dropped.
    fn reserve(&self, target: &str) -> Result<Busy<'_>, Failure> {
        if self.state().busy.insert(target.to_owned()) {
            let state = &self.state;
            let target = target.to_owned();
            return Ok(Busy { state, target });
        }
        let text = format!("another order for {target} is being carried out");
        Err(Failure::new(ErrorCode::Conflict, text))
    }
}

struct Busy<'a> {
    state: &'a Mutex<State>,
    target: String,
}

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        lock(self.state).busy.remove(&self.target);
    }
}

/// What was shown, without the command line: it may contain a password.
fn facts(text: &str) -> String {
    let lines = text.lines().filter(|line| !line.starts_with("Program"));
    lines.collect::<Vec<_>>().join("\n")
}
