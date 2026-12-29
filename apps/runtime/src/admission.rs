//! Connects the runtime with the issuer of identities.

use qf_crypto::SigningKey;
use qf_identity::{Binding, Identity, Request, obtain};
use qf_runtime::{Admission, Run};
use qf_types::Failure;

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
        let binding = Binding {
            cube: run.cube.clone(),
            generation: run.generation,
            image: run.image,
            boot: run.boot.clone(),
        };
        let key = SigningKey::generate()?;
        let identity = obtain(&Request::new(binding, &key)?)?;
        let name = identity.key().fingerprint().to_string();
        self.current = Some((key, identity));
        Ok(name)
    }
}
