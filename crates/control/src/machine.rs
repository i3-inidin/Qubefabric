//! The screen and the keyboard of virtual machines.
//!
//! Nobody can confirm every single key. So whoever uses them needs the role for
//! commands, and the audit says once for each session that they did.

use qf_access::Role;
use qf_audit::{Journal, Step};
use qf_protocol::Reply;
use qf_types::{ErrorCode, Failure};

use crate::control::{Caller, Control};
use crate::orders::{Executor, Outcome, name};

impl<E: Executor, J: Journal> Control<E, J> {
    pub(crate) fn screen(&self, cube: &str, seen: &str, wait: bool) -> Result<Reply, Failure> {
        let mut words = vec!["machine-screen", name(cube)?];
        words.extend(wait.then_some("wait"));
        let Outcome { code, text } = self.executor.run(&words, seen.as_bytes())?;
        Ok(Reply::Result { code, text })
    }

    pub(crate) fn press(
        &self,
        caller: &Caller<'_>,
        cube: &str,
        acts: &str,
    ) -> Result<Reply, Failure> {
        let cube = name(cube)?;
        if !self.active(caller).contains(&Role::Commands) {
            let text = "this needs the role commands, which is not active at the moment";
            return Err(Failure::new(ErrorCode::Denied, text));
        }
        let use_of = (caller.name.to_owned(), cube.to_owned());
        if !self.state().machines.contains(&use_of) {
            let target = format!("cube {cube}");
            self.journal
                .record(caller.event("use-machine", &target, Step::Done, ""))?;
            self.state().machines.insert(use_of);
        }
        let words = ["machine-press", cube];
        let Outcome { code, text } = self.executor.run(&words, acts.as_bytes())?;
        Ok(Reply::Result { code, text })
    }
}
