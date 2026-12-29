//! Texts for people who only look.

use std::fmt::Write;

use qf_access::Role;
use qf_approval::Activations;
use qf_audit::{Line, Reading, Step, date};
use qf_login::Session;

/// The own account.
pub fn account(session: &Session, held: &[Role], active: Option<&Activations>) -> String {
    let mut text = format!(
        "Account   {}\nKey       {}\nSession   ends in {} min at the latest",
        session.account,
        session.personal_key,
        session.minutes_left()
    );
    for role in held {
        let state = active
            .and_then(|active| active.minutes_left(*role))
            .map_or_else(
                || format!("not active, see: qf role activate {}", role.name()),
                |minutes| format!("active for {minutes} min"),
            );
        let _ = write!(text, "\nRole      {:<12} {state}", role.name());
    }
    text
}

/// The latest entries of the audit and everything that is wrong with it.
pub fn audit(reading: &Reading, last: u32) -> String {
    let count = usize::try_from(last).unwrap_or(usize::MAX);
    let first = reading.lines.len().saturating_sub(count);
    let mut text = String::new();
    for line in &reading.lines[first..] {
        let _ = writeln!(text, "{}", entry(line));
    }
    if reading.damage.is_empty() {
        let _ = write!(text, "{} entries, complete", reading.lines.len());
    } else {
        let _ = write!(text, "WARNING: the audit was damaged or changed");
        for place in &reading.damage {
            let _ = write!(text, "\n  {place}");
        }
    }
    text
}

fn entry(line: &Line) -> String {
    let entry = &line.entry;
    let step = match entry.step {
        Step::Confirmed => "confirmed",
        Step::Done => "done",
        Step::Failed => "FAILED",
        Step::Refused => "REFUSED",
        Step::Unclear => "UNCLEAR",
    };
    let detail = entry.detail.replace('\n', "; ");
    let text = format!(
        "{:>5}  {} UTC  {}  {}  {}  {step}  {detail}",
        line.number,
        date(line.time),
        entry.actor,
        entry.action,
        entry.target,
    );
    text.trim_end().to_owned()
}
