//! The error every module returns: a code for programs, a text for people.

use crate::ErrorCode;

/// Why a request did not succeed.
///
/// The text names what a person can do about it. It must not contain secrets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    code: ErrorCode,
    message: String,
    missing_function: bool,
}

impl Failure {
    /// Creates a failure with its code and an explanation.
    #[must_use]
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            missing_function: false,
        }
    }

    /// The honest answer for a function that has not been built yet.
    #[must_use]
    pub fn not_available_yet(what: &str) -> Self {
        Self {
            code: ErrorCode::Unavailable,
            message: format!("{what}: not available yet"),
            missing_function: true,
        }
    }

    /// The code that decides how a caller may react.
    #[must_use]
    pub const fn code(&self) -> ErrorCode {
        self.code
    }

    /// Whether the function itself is missing, as opposed to a fault.
    #[must_use]
    pub const fn is_missing_function(&self) -> bool {
        self.missing_function
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Failure {}

/// Turns any error into a [`Failure`] that says what was being attempted.
pub trait OrFail<T> {
    /// Keeps the value or explains the error with `what`.
    ///
    /// # Errors
    ///
    /// Returns a [`Failure`] with the given code if `self` is an error.
    fn or_fail(self, code: ErrorCode, what: &str) -> Result<T, Failure>;
}

impl<T, E: std::fmt::Display> OrFail<T> for Result<T, E> {
    fn or_fail(self, code: ErrorCode, what: &str) -> Result<T, Failure> {
        self.map_err(|error| Failure::new(code, format!("{what}: {error}")))
    }
}
