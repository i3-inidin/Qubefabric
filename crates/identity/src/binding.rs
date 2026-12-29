//! What an identity consists of and how it is checked.

use qf_crypto::{PublicKey, Purpose, SigningKey, bytes, digest, join};
use qf_types::{Digest, Failure, Generation, Id};
use serde::{Deserialize, Serialize};

/// Under whose authority an identity is issued.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Domain {
    /// Random name of the server. It stays the same over restarts.
    pub host: String,
    /// Epoch of the local authority. It increases when the authority begins
    /// anew or, later, hands its rights over to a group of servers.
    pub epoch: u64,
    /// Identifies the current start of the server.
    pub boot: String,
}

/// The facts an identity is bound to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding {
    /// Server, epoch and server start.
    pub domain: Domain,
    /// The service. It stays the same over all runs. On a single server it is
    /// the name of the Cube.
    pub service: Id,
    /// Random name of this run. No other run on any server ever has it.
    pub instance: String,
    /// Number of the run within the service. It only ever increases.
    pub generation: Generation,
    /// The verified image.
    pub image: Digest,
}

impl Binding {
    /// The exact bytes to be signed.
    fn bytes(&self, key: &PublicKey) -> Vec<u8> {
        let generation = self.generation.get().to_be_bytes();
        let fields: [&[u8]; 8] = [
            self.domain.host.as_bytes(),
            &self.domain.epoch.to_be_bytes(),
            self.domain.boot.as_bytes(),
            self.service.as_str().as_bytes(),
            self.instance.as_bytes(),
            &generation,
            self.image.as_bytes(),
            key.as_raw(),
        ];
        join(&fields)
    }
}

/// A run asks for its identity. The signature proves that it owns the key.
#[derive(Debug, Clone)]
pub struct Request {
    pub(crate) binding: Binding,
    pub(crate) key: PublicKey,
    signature: Vec<u8>,
}

impl Request {
    /// Signs a request with the new key of a run.
    ///
    /// # Errors
    ///
    /// Fails if signing is not possible.
    pub fn new(binding: Binding, key: &SigningKey) -> Result<Self, Failure> {
        let public = key.public()?;
        let signature = key.sign(Purpose::IdentityRequest, &binding.bytes(&public))?;
        Ok(Self {
            binding,
            key: public,
            signature,
        })
    }

    /// The form in which it is sent.
    #[must_use]
    pub fn to_document(&self) -> Document {
        Document::new(&self.binding, &self.key, &self.signature)
    }

    /// Reads it back. Nothing is checked yet.
    #[must_use]
    pub fn from_document(document: Document) -> Option<Self> {
        let (binding, key, signature) = document.parts()?;
        Some(Self {
            binding,
            key,
            signature,
        })
    }

    pub(crate) fn is_genuine(&self) -> bool {
        let bytes = self.binding.bytes(&self.key);
        self.key
            .verify(Purpose::IdentityRequest, &bytes, &self.signature)
    }
}

/// A confirmed identity. It contains no secret.
#[derive(Debug, Clone)]
pub struct Identity {
    binding: Binding,
    key: PublicKey,
    signature: Vec<u8>,
}

impl Identity {
    pub(crate) fn confirm(request: Request, issuer: &SigningKey) -> Result<Self, Failure> {
        let bytes = request.binding.bytes(&request.key);
        Ok(Self {
            signature: issuer.sign(Purpose::Identity, &bytes)?,
            binding: request.binding,
            key: request.key,
        })
    }

    /// The key that belongs to this run.
    #[must_use]
    pub const fn key(&self) -> &PublicKey {
        &self.key
    }

    /// The facts this identity is bound to.
    #[must_use]
    pub const fn binding(&self) -> &Binding {
        &self.binding
    }

    /// Whether this issuer has confirmed exactly these facts.
    #[must_use]
    pub fn is_for(&self, expected: &Binding, issuer: &PublicKey) -> bool {
        self.binding == *expected && self.is_from(issuer)
    }

    /// Checksum of all facts and the key. It stands for exactly this run.
    #[must_use]
    pub fn digest(&self) -> Digest {
        digest(&self.binding.bytes(&self.key))
    }

    /// Whether this issuer has confirmed it.
    #[must_use]
    pub fn is_from(&self, issuer: &PublicKey) -> bool {
        let bytes = self.binding.bytes(&self.key);
        issuer.verify(Purpose::Identity, &bytes, &self.signature)
    }

    /// The form in which it is stored and sent.
    #[must_use]
    pub fn to_document(&self) -> Document {
        Document::new(&self.binding, &self.key, &self.signature)
    }

    /// Reads it back. Nothing is checked yet.
    #[must_use]
    pub fn from_document(document: Document) -> Option<Self> {
        let (binding, key, signature) = document.parts()?;
        Some(Self {
            binding,
            key,
            signature,
        })
    }
}

/// A request or an identity as stored or sent.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Document {
    host: String,
    epoch: u64,
    boot: String,
    service: String,
    instance: String,
    generation: u64,
    image: String,
    #[serde(with = "bytes")]
    key: Vec<u8>,
    #[serde(with = "bytes")]
    signature: Vec<u8>,
}

impl Document {
    fn new(binding: &Binding, key: &PublicKey, signature: &[u8]) -> Self {
        Self {
            host: binding.domain.host.clone(),
            epoch: binding.domain.epoch,
            boot: binding.domain.boot.clone(),
            service: binding.service.to_string(),
            instance: binding.instance.clone(),
            generation: binding.generation.get(),
            image: binding.image.to_string(),
            key: key.as_raw().to_vec(),
            signature: signature.to_vec(),
        }
    }

    fn parts(self) -> Option<(Binding, PublicKey, Vec<u8>)> {
        let binding = Binding {
            domain: Domain {
                host: self.host,
                epoch: self.epoch,
                boot: self.boot,
            },
            service: Id::parse(&self.service).ok()?,
            instance: self.instance,
            generation: Generation::new(self.generation),
            image: Digest::parse(&self.image).ok()?,
        };
        Some((
            binding,
            PublicKey::from_raw(&self.key).ok()?,
            self.signature,
        ))
    }
}
