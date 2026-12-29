//! The last question before a run begins: who is it?

use qf_types::{Digest, Failure, Generation, Id};

/// The run that is about to begin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    /// Name of the Cube.
    pub cube: Id,
    /// Name that no other run on any server ever has.
    pub instance: String,
    /// Number of the run.
    pub generation: Generation,
    /// The verified image.
    pub image: Digest,
    /// Identifies the current start of the server.
    pub boot: String,
}

/// Provides identities. The runtime only asks, it never issues one itself.
pub trait Admission {
    /// Obtains and checks a fresh identity for exactly this run. Returns its
    /// short name. The identity lasts as long as this value.
    ///
    /// # Errors
    ///
    /// Any failure prevents the start. No process exists at this point.
    fn admit(&mut self, run: &Run) -> Result<String, Failure>;
}
