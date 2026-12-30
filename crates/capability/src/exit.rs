//! The way out to the internet.

use std::fmt;

use qf_types::{ErrorCode, Failure, Id, OrFail};
use serde::{Deserialize, Serialize};

use crate::Target;

/// A Cube may open connections to a target on the internet.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Exit {
    /// The Cube.
    pub from: Id,
    /// Where it may go.
    pub to: Target,
}

impl Exit {
    /// Reads a rule from its parts.
    ///
    /// # Errors
    ///
    /// Fails for a wrong name or target.
    pub fn parse(from: &str, to: &str) -> Result<Self, Failure> {
        let from = Id::parse(from).or_fail(ErrorCode::Invalid, "invalid Cube name")?;
        if from.is_internet() {
            let text = "the internet is no Cube";
            return Err(Failure::new(ErrorCode::Invalid, text));
        }
        let to = Target::parse(to)?;
        Ok(Self { from, to })
    }
}

impl fmt::Display for Exit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} -> internet, {}", self.from, self.to)
    }
}
