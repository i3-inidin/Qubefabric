//! Connects the runtime with the issuer of identities and with the local
//! authority.

use qf_capability::{Pass, Passport};
use qf_crypto::{PublicKey, SigningKey};
use qf_identity::{Binding, Domain, Identity, Request, obtain};
use qf_quorum::{sheet, standing};
use qf_runtime::{Admission, Papers, Run};
use qf_service::uptime;
use qf_types::{ErrorCode, Failure, OrFail};

use crate::keys::trust;

/// Obtains identities for runs that are about to begin.
pub struct Desk;

/// Holds the identity of one run for as long as the run lasts.
///
/// The private key exists in the memory of the supervisor only. It is never
/// stored in a file, and neither the program inside the Cube nor its endpoint
/// can reach it. It is lost together with the supervisor: such a Cube has no
/// connections any more and needs a restart to get an identity again.
struct Holder {
    key: SigningKey,
    identity: Identity,
    issuer: String,
}

impl Admission for Desk {
    fn admit(&self, run: &Run) -> Result<Box<dyn Papers>, Failure> {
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
        let (identity, issuer) = obtain(&Request::new(binding, &key)?)?;
        // Asked last: unpacking takes time, and a key that was withdrawn in the
        // meantime must not start anything any more.
        let trust = trust()?;
        let mut keys = trust.keys().iter();
        if !keys.any(|key| key.fingerprint().to_string() == run.signer) {
            let text = "the key that signed the image is no longer trusted";
            return Err(Failure::new(ErrorCode::Denied, text));
        }
        let issuer = String::from_utf8(issuer.to_pem()?).or_fail(ErrorCode::Invalid, "issuer")?;
        Ok(Box::new(Holder {
            key,
            identity,
            issuer,
        }))
    }
}

impl Papers for Holder {
    fn name(&self) -> String {
        self.identity.key().fingerprint().to_string()
    }

    fn passport(&self, endpoint: &PublicKey) -> Result<Passport, Failure> {
        let service = &self.identity.binding().service;
        // Whether the epoch still fits is checked by the endpoint.
        let sheet = sheet(service, &self.identity.digest().to_string())?;
        Ok(Passport {
            pass: Pass::new(&self.identity, &self.key, endpoint, uptime()?)?,
            issuer: self.issuer.clone(),
            sheet,
        })
    }
}
