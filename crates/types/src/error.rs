//! Error codes shared by all contracts.

/// The closed list of answers a module may give when it does not succeed.
///
/// None of them is a partial permission. A caller that receives an error has
/// no approval, whatever else the answer contains.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ErrorCode {
    /// Input or version is wrong. Nothing happened.
    Invalid,
    /// Not allowed. Do not look for a way around it.
    Denied,
    /// A required proof is missing. Obtain it again.
    MissingProof,
    /// The provider cannot answer, or the function does not exist yet.
    Unavailable,
    /// The state has changed. Read it again and check the effects.
    Conflict,
    /// It is unclear whether the action took effect. Compare the state under
    /// the same request and never run it a second time.
    UnknownOutcome,
    /// The data is outdated. Request the current state.
    Stale,
    /// Messages are missing. Fetch the complete confirmed state.
    Gap,
    /// A limit is used up. Stop the affected part.
    Exhausted,
    /// Locked locally until a verified return.
    Blocked,
}

impl ErrorCode {
    const ALL: [Self; 10] = [
        Self::Invalid,
        Self::Denied,
        Self::MissingProof,
        Self::Unavailable,
        Self::Conflict,
        Self::UnknownOutcome,
        Self::Stale,
        Self::Gap,
        Self::Exhausted,
        Self::Blocked,
    ];

    /// Name used between services.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Invalid => "invalid",
            Self::Denied => "denied",
            Self::MissingProof => "missingProof",
            Self::Unavailable => "unavailable",
            Self::Conflict => "conflict",
            Self::UnknownOutcome => "unknownOutcome",
            Self::Stale => "stale",
            Self::Gap => "gap",
            Self::Exhausted => "exhausted",
            Self::Blocked => "blocked",
        }
    }

    /// Finds a code by its name.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|code| code.name() == name)
    }
}
