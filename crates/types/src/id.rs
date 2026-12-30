//! Identifiers.

use serde::{Deserialize, Serialize};

use crate::Malformed;

/// A non-empty identifier that is unique within its namespace.
///
/// Allowed are lowercase letters, digits and hyphens. An identifier starts and
/// ends with a letter or digit. This makes it safe to use as a file or cgroup
/// name: it can never contain a path separator or be `..`.
///
/// ```
/// use qf_types::Id;
/// assert!(Id::parse("web-1").is_ok());
/// assert!(Id::parse("../etc").is_err());
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Id(String);

impl Id {
    /// Longest accepted identifier in bytes.
    pub const MAX_LEN: usize = 64;

    /// Checks the text and turns it into an identifier.
    ///
    /// # Errors
    ///
    /// Returns [`Malformed`] if the text is empty, too long or contains
    /// characters that are not allowed.
    pub fn parse(text: &str) -> Result<Self, Malformed> {
        if text.is_empty() {
            return Err(Malformed("identifier is empty"));
        }
        if text.len() > Self::MAX_LEN {
            return Err(Malformed("identifier is longer than 64 characters"));
        }
        let allowed = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
        if !text.bytes().all(allowed) {
            return Err(Malformed(
                "identifier may only contain a-z, 0-9 and hyphens",
            ));
        }
        if text.starts_with('-') || text.ends_with('-') {
            return Err(Malformed(
                "identifier must start and end with a letter or digit",
            ));
        }
        Ok(Self(text.to_owned()))
    }

    /// The reserved name of everything outside of this platform. No Cube can
    /// have it.
    #[must_use]
    pub fn internet() -> Self {
        Self("internet".to_owned())
    }

    /// The name of the one Cube that receives the visitors of all websites.
    #[must_use]
    pub fn ingress() -> Self {
        Self("ingress".to_owned())
    }

    /// Whether this is the reserved name of the internet.
    #[must_use]
    pub fn is_internet(&self) -> bool {
        self.0 == "internet"
    }

    /// The identifier as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Id {
    type Error = Malformed;

    fn try_from(text: String) -> Result<Self, Malformed> {
        Self::parse(&text)
    }
}

impl From<Id> for String {
    fn from(id: Id) -> Self {
        id.0
    }
}

impl std::fmt::Display for Id {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_plain_names_up_to_the_limit() {
        for text in ["a", "web-1", "0", &"x".repeat(Id::MAX_LEN)] {
            assert_eq!(Id::parse(text).unwrap().as_str(), text);
        }
    }

    #[test]
    fn rejects_everything_that_could_leave_a_directory_or_confuse_a_reader() {
        let too_long = "x".repeat(Id::MAX_LEN + 1);
        for text in [
            "", ".", "..", "a/b", "a\\b", "A", "a b", "a\n", "a\0", "-a", "a-", "ä", &too_long,
        ] {
            assert!(Id::parse(text).is_err(), "accepted {text:?}");
        }
    }
}
