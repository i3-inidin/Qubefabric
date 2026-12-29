//! Says what became of an order, without carrying anything out.

use qf_audit::{Journal, Step};
use qf_protocol::{Reply, exit};
use qf_types::{ErrorCode, Failure};

use crate::control::Control;
use crate::orders::Executor;
use crate::previews::Progress;
use crate::views;

impl<E: Executor, J: Journal> Control<E, J> {
    /// First asks the memory, then the audit. The audit also knows orders from
    /// before a restart of this service.
    pub(crate) fn order(&self, name: &str) -> Result<Reply, Failure> {
        let known = self.state().previews.progress(name);
        let (code, text) = match known {
            Some(Progress::Finished(reply)) => return Ok(reply),
            Some(Progress::Running) => (
                exit::RUNNING,
                "the order is still being carried out".to_owned(),
            ),
            Some(Progress::Open) => (
                exit::FAILED,
                "the order has not been carried out, nothing was changed so far".to_owned(),
            ),
            None => self.recorded(name)?,
        };
        Ok(Reply::Result { code, text })
    }

    fn recorded(&self, name: &str) -> Result<(u8, String), Failure> {
        let lines = if name.is_empty() {
            Vec::new()
        } else {
            self.journal.order(name)?
        };
        let Some(last) = lines.last() else {
            let text = "the server knows no order of this name. Please check yourself what is \
                        in effect";
            return Err(Failure::new(ErrorCode::UnknownOutcome, text));
        };
        let done = last.entry.step == Step::Done;
        let mut entries: Vec<String> = lines.iter().map(views::entry).collect();
        if last.entry.step == Step::Confirmed {
            let text = "UNCLEAR: the result could not be recorded. Please check yourself what is \
                        in effect";
            entries.push(text.to_owned());
        }
        let code = if done { 0 } else { exit::FAILED };
        Ok((code, entries.join("\n")))
    }
}
