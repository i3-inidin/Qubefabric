//! Questions to the assistant.
//!
//! Everybody who can look may ask, because it only learns what they can see. A change
//! that it suggests takes the usual way.

use qf_audit::Journal;
use qf_protocol::{Command, Reply};
use qf_types::{ErrorCode, Failure};
use serde_json::json;

use crate::control::{Caller, Control};
use crate::orders::{Executor, Outcome};

impl<E: Executor, J: Journal> Control<E, J> {
    pub(crate) fn assist(
        &self,
        caller: &Caller<'_>,
        command: &Command,
    ) -> Result<Reply, Failure> {
        // Nobody reads the questions of others.
        let account = caller.account.name.as_str();
        let (words, input) = match command {
            Command::Assistant { data: true } => {
                let data = self.data(&["assist", account, "data"])?;
                return Ok(Reply::Data { data });
            }
            Command::Assistant { data: false } => (vec!["assist", account], String::new()),
            Command::Ask {
                question,
                cube,
                output,
            } => {
                let question = json!({ "question": question, "cube": cube, "output": output });
                (vec!["assist-ask", account], question.to_string())
            }
            Command::CancelAnswer => (vec!["assist-cancel"], String::new()),
            Command::ForgetAnswers => (vec!["assist-forget", account], String::new()),
            _ => return Err(Failure::new(ErrorCode::Invalid, "no question")),
        };
        let Outcome { code, text } = self.executor.run(&words, input.as_bytes())?;
        Ok(Reply::Result { code, text })
    }
}
