//! Counters that only ever move forward.

/// Incarnation of an object. A restarted Cube has the same name but a new
/// generation, so proofs of the previous run no longer fit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Generation(u64);

/// Version of an object's stored state within one generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Revision(u64);

macro_rules! counter {
    ($name:ident) => {
        impl $name {
            /// Creates the counter from a stored number.
            #[must_use]
            pub const fn new(value: u64) -> Self {
                Self(value)
            }

            /// The counter as a number.
            #[must_use]
            pub const fn get(self) -> u64 {
                self.0
            }

            /// The following value, or `None` once the range is used up.
            ///
            /// It never wraps around: starting again at zero would make old
            /// proofs valid once more.
            #[must_use]
            pub const fn next(self) -> Option<Self> {
                match self.0.checked_add(1) {
                    Some(value) => Some(Self(value)),
                    None => None,
                }
            }
        }
    };
}

counter!(Generation);
counter!(Revision);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_forward_and_never_wraps() {
        assert_eq!(Generation::new(0).next(), Some(Generation::new(1)));
        assert!(Revision::new(2) > Revision::new(1));
        assert_eq!(Generation::new(u64::MAX).next(), None);
        assert_eq!(Revision::new(u64::MAX).next(), None);
    }
}
