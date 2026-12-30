//! Connects the runtime with the issuer of identities and with the local
//! authority.

use std::sync::{Mutex, MutexGuard, PoisonError};

use qf_capability::{Pass, Passport};
use qf_crypto::{PublicKey, SigningKey, digest, random_name};
use qf_identity::{Binding, Domain, Identity, Request, obtain};
use qf_quorum::{sheet, standing};
use qf_runtime::{Admission, Papers, Run, next_gateway};
use qf_service::{boot, uptime};
use qf_types::{ErrorCode, Failure, Id, OrFail};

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
        let holder = Holder::new(run)?;
        // Asked last: unpacking takes time, and a key that was withdrawn in the
        // meantime must not start anything any more.
        let trust = trust()?;
        let mut keys = trust.keys().iter();
        if !keys.any(|key| key.fingerprint().to_string() == run.signer) {
            let text = "the key that signed the image is no longer trusted";
            return Err(Failure::new(ErrorCode::Denied, text));
        }
        Ok(Box::new(holder))
    }
}

impl Holder {
    /// Obtains an identity for this run.
    fn new(run: &Run) -> Result<Self, Failure> {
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
        let issuer = String::from_utf8(issuer.to_pem()?);
        Ok(Self {
            key,
            identity,
            issuer: issuer.or_fail(ErrorCode::Invalid, "issuer")?,
        })
    }
}

/// Holds the identity of the gateway to the internet.
///
/// Nobody restarts the gateway after the authority of this server has begun
/// anew. So it gets a new identity then, and only rights from the new state.
struct Gateway(Mutex<Holder>);

/// Obtains an identity for the gateway. Its image is the program itself.
pub fn admit_gateway() -> Result<Box<dyn Papers>, Failure> {
    Ok(Box::new(Gateway(Mutex::new(gateway()?))))
}

fn gateway() -> Result<Holder, Failure> {
    let what = "cannot read the program of the gateway";
    let program = std::env::current_exe().map(|own| own.with_file_name("qf-gateway"));
    let program = program.and_then(std::fs::read);
    Holder::new(&Run {
        cube: Id::internet(),
        instance: random_name()?,
        generation: next_gateway()?,
        image: digest(&program.or_fail(ErrorCode::Unavailable, what)?),
        signer: String::new(),
        boot: boot()?,
    })
}

impl Gateway {
    fn holder(&self) -> MutexGuard<'_, Holder> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Papers for Gateway {
    fn name(&self) -> String {
        self.holder().name()
    }

    fn passport(&self, endpoint: &PublicKey) -> Result<Passport, Failure> {
        let mut holder = self.holder();
        let standing = standing()?;
        let domain = &holder.identity.binding().domain;
        if (&domain.host, domain.epoch) != (&standing.host, standing.epoch) {
            *holder = gateway()?;
        }
        holder.passport(endpoint)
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
