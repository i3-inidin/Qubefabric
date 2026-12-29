//! What an identity consists of and how it is checked.

use qf_crypto::{PublicKey, Purpose, SigningKey, join};
use qf_types::{Digest, Failure, Generation, Id};
use serde::{Deserialize, Serialize};

/// The facts an identity is bound to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding {
    /// Name of the Cube. It stays the same over all runs.
    pub cube: Id,
    /// Number of the run. It only ever increases.
    pub generation: Generation,
    /// The verified image.
    pub image: Digest,
    /// Identifies the server start in which the run takes place.
    pub boot: String,
}

impl Binding {
    /// The exact bytes to be signed.
    fn bytes(&self, key: &PublicKey) -> Vec<u8> {
        let generation = self.generation.get().to_be_bytes();
        let fields: [&[u8]; 5] = [
            self.cube.as_str().as_bytes(),
            &generation,
            self.image.as_bytes(),
            self.boot.as_bytes(),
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

    pub(crate) fn is_from(&self, issuer: &PublicKey) -> bool {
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

/// A request or an identity as stored or sent. The form for other servers is
/// decided together with the protected connections in area 2.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Document {
    cube: String,
    generation: u64,
    image: String,
    boot: String,
    key: Vec<u8>,
    signature: Vec<u8>,
}

impl Document {
    fn new(binding: &Binding, key: &PublicKey, signature: &[u8]) -> Self {
        Self {
            cube: binding.cube.to_string(),
            generation: binding.generation.get(),
            image: binding.image.to_string(),
            boot: binding.boot.clone(),
            key: key.as_raw().to_vec(),
            signature: signature.to_vec(),
        }
    }

    fn parts(self) -> Option<(Binding, PublicKey, Vec<u8>)> {
        let binding = Binding {
            cube: Id::parse(&self.cube).ok()?,
            generation: Generation::new(self.generation),
            image: Digest::parse(&self.image).ok()?,
            boot: self.boot,
        };
        Some((
            binding,
            PublicKey::from_raw(&self.key).ok()?,
            self.signature,
        ))
    }
}
