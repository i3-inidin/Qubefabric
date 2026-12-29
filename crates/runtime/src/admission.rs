//! The last question before a run begins: who is it, and may it still start?

use qf_capability::Passport;
use qf_crypto::PublicKey;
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
    /// Short name of the key that signed the image.
    pub signer: String,
    /// Identifies the current start of the server.
    pub boot: String,
}

/// Provides identities. The runtime only asks, it never issues one itself.
pub trait Admission {
    /// Obtains and checks a fresh identity for exactly this run.
    ///
    /// Preparing a run takes time. Whether the signer is still trusted has to
    /// be asked again here.
    ///
    /// # Errors
    ///
    /// Any failure prevents the start. No process exists at this point.
    fn admit(&self, run: &Run) -> Result<Box<dyn Papers>, Failure>;
}

/// The identity of one run. It lasts as long as this value.
pub trait Papers: Send {
    /// Its short name.
    fn name(&self) -> String;

    /// Asks what the run may connect to at this moment and vouches for the key
    /// of its endpoint.
    ///
    /// # Errors
    ///
    /// `Unavailable` or `UnknownOutcome` if nobody could be asked. Every other
    /// code means that the run has no rights any more.
    fn passport(&self, endpoint: &PublicKey) -> Result<Passport, Failure>;
}
