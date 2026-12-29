//! Asks another service.

use std::os::unix::net::UnixStream;
use std::time::Duration;

use qf_protocol::{receive, send};
use qf_types::{ErrorCode, Failure, OrFail};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::place::Service;

/// What `qf-api` asks `qf-host` to do.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Errand {
    /// Words for the helper with root rights.
    pub words: Vec<String>,
    /// Its input, for example a manifest.
    pub input: String,
}

/// What came of it.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Report {
    /// Exit code of the helper.
    pub code: u8,
    /// Its output for people.
    pub text: String,
}

/// An answer or the reason why there is none.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Answer<T> {
    Done(T),
    Failed {
        code: String,
        missing: bool,
        text: String,
    },
}

impl<T> From<Result<T, Failure>> for Answer<T> {
    fn from(result: Result<T, Failure>) -> Self {
        match result {
            Ok(value) => Self::Done(value),
            Err(failure) => Self::Failed {
                code: failure.code().name().to_owned(),
                missing: failure.is_missing_function(),
                text: failure.to_string(),
            },
        }
    }
}

impl<T> From<Answer<T>> for Result<T, Failure> {
    fn from(answer: Answer<T>) -> Self {
        match answer {
            Answer::Done(value) => Ok(value),
            Answer::Failed {
                missing: true,
                text,
                ..
            } => Err(Failure::not_available_yet(
                text.trim_end_matches(": not available yet"),
            )),
            Answer::Failed { code, text, .. } => {
                let code = ErrorCode::parse(&code).unwrap_or(ErrorCode::UnknownOutcome);
                Err(Failure::new(code, text))
            }
        }
    }
}

/// Asks a service one question.
///
/// # Errors
///
/// Passes on the failure of the service. `Unavailable` means that it never got
/// the question, `UnknownOutcome` that its answer is missing.
pub fn call<Q: Serialize, A: DeserializeOwned>(
    service: Service,
    question: &Q,
) -> Result<A, Failure> {
    ask(service, question, service.patience())
}

/// The same for work that may take any time.
///
/// # Errors
///
/// The same.
pub fn call_and_wait<Q: Serialize, A: DeserializeOwned>(
    service: Service,
    question: &Q,
) -> Result<A, Failure> {
    ask(service, question, None)
}

fn ask<Q: Serialize, A: DeserializeOwned>(
    service: Service,
    question: &Q,
    patience: Option<Duration>,
) -> Result<A, Failure> {
    let what = format!("the service {} does not answer", service.name());
    let stream = UnixStream::connect(service.socket()).or_fail(ErrorCode::Unavailable, &what)?;
    send(&stream, question)?;
    receive::<Answer<A>>(&stream, patience)
        .map_err(|_| Failure::new(ErrorCode::UnknownOutcome, what))?
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_keeps_its_meaning_on_the_way() {
        for failure in [
            Failure::new(ErrorCode::Stale, "too old"),
            Failure::not_available_yet("a volume"),
        ] {
            let sent = Answer::<()>::from(Err(failure.clone()));
            assert_eq!(Result::from(sent), Err(failure));
        }
        assert_eq!(Result::from(Answer::from(Ok(7))), Ok(7));
    }
}
