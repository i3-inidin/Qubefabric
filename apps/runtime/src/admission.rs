//! Connects the runtime with the issuer of identities.

use qf_crypto::SigningKey;
use qf_identity::{Binding, Domain, Identity, Request, obtain};
use qf_quorum::standing;
use qf_runtime::{Admission, Run};
use qf_types::{ErrorCode, Failure};

use crate::keys::trust;

/// Holds the identity of one run for as long as the run lasts.
///
/// The private key exists in the memory of the supervisor only. It is never
/// stored in a file and the program inside the Cube cannot reach it. The
/// protected connections of area 2 will use it. It is lost together with the
/// supervisor: such a Cube needs a restart to get an identity again.
#[derive(Default)]
pub struct Desk {
    current: Option<(SigningKey, Identity)>,
}

impl Admission for Desk {
    fn admit(&mut self, run: &Run) -> Result<String, Failure> {
        let standing = standing()?;
        let binding = Binding {
            domain: Domain {
                host: standing.host,
                epoch: standing.epoch,
                boot: run.boot.clone(),
            },
            service: run.cube.clone(),
            instance: run.instance.clone(),
            generation: run.generation,
            image: run.image,
        };
        let key = SigningKey::generate()?;
        let identity = obtain(&Request::new(binding, &key)?)?;
        // Asked last: unpacking takes time, and a key that was withdrawn in the
        // meantime must not start anything any more.
        let trust = trust()?;
        let mut keys = trust.keys().iter();
        if !keys.any(|key| key.fingerprint().to_string() == run.signer) {
            let text = "the key that signed the image is no longer trusted";
            return Err(Failure::new(ErrorCode::Denied, text));
        }
        let name = identity.key().fingerprint().to_string();
        self.current = Some((key, identity));
        Ok(name)
    }
}
