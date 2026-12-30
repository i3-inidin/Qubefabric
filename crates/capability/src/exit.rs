//! The way out to the internet.

use std::fmt;

use qf_types::Id;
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

impl fmt::Display for Exit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} -> internet, {}", self.from, self.to)
    }
}
