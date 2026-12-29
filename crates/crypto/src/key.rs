//! Keys for signing and for checking signatures.

use std::fmt;

use openssl::pkey::{KeyType, PKey, Private, Public};
use openssl::rand::rand_priv_bytes;
use openssl::sha::sha256;
use openssl::sign::{Signer, Verifier};
use qf_types::{ErrorCode, Failure, OrFail};

use crate::Purpose;

const METHOD: KeyType = KeyType::ML_DSA_65;

/// A short name for a public key, for people and file names.
///
/// It is long enough not to be forged, but it never replaces the key: checks
/// always use the complete key.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Fingerprint(String);

impl Fingerprint {
    /// Reads a fingerprint.
    ///
    /// # Errors
    ///
    /// Fails unless the text consists of 40 lowercase hex digits.
    pub fn parse(text: &str) -> Result<Self, Failure> {
        let hex = |byte: u8| matches!(byte, b'0'..=b'9' | b'a'..=b'f');
        if text.len() == 40 && text.bytes().all(hex) {
            return Ok(Self(text.to_owned()));
        }
        let what = "a key is named by 40 digits from 0-9 and a-f";
        Err(Failure::new(ErrorCode::Invalid, what))
    }
}

impl fmt::Display for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A key that can sign. It never appears in output or error messages.
pub struct SigningKey(PKey<Private>);

impl SigningKey {
    /// Creates a new random key.
    ///
    /// # Errors
    ///
    /// Fails if the system has no random numbers or an OpenSSL without ML-DSA.
    pub fn generate() -> Result<Self, Failure> {
        let what = "cannot create a key";
        let mut seed = [0; 32];
        rand_priv_bytes(&mut seed).or_fail(ErrorCode::Unavailable, what)?;
        PKey::private_key_from_seed(None, METHOD, None, &seed)
            .map(Self)
            .or_fail(ErrorCode::Unavailable, what)
    }

    /// Reads a private key in PEM form.
    ///
    /// # Errors
    ///
    /// Fails for damaged files and for keys of another method.
    pub fn from_pem(pem: &[u8]) -> Result<Self, Failure> {
        // The library's own message is left out. It could describe the content.
        PKey::private_key_from_pem_callback(pem, |_| Ok(0))
            .ok()
            .filter(|key| key.is_a(METHOD))
            .map(Self)
            .ok_or_else(|| Failure::new(ErrorCode::Invalid, "this is no ML-DSA-65 private key"))
    }

    /// The private key in PEM form, for a file only its owner can read.
    ///
    /// # Errors
    ///
    /// Fails if the library cannot export the key.
    pub fn to_pem(&self) -> Result<Vec<u8>, Failure> {
        self.0
            .private_key_to_pem_pkcs8()
            .or_fail(ErrorCode::Unavailable, "cannot export the key")
    }

    /// The matching public key.
    ///
    /// # Errors
    ///
    /// Fails if the library cannot export the key.
    pub fn public(&self) -> Result<PublicKey, Failure> {
        let what = "cannot derive the public key";
        let raw = self.0.raw_public_key();
        PublicKey::from_raw(&raw.or_fail(ErrorCode::Unavailable, what)?)
    }

    /// Signs the content for one purpose.
    ///
    /// # Errors
    ///
    /// Fails if the library cannot sign.
    pub fn sign(&self, purpose: Purpose, content: &[u8]) -> Result<Vec<u8>, Failure> {
        Signer::new_without_digest(&self.0)
            .and_then(|mut signer| signer.sign_oneshot_to_vec(&purpose.message(content)))
            .or_fail(ErrorCode::Unavailable, "cannot sign")
    }
}

/// A key that can check signatures.
#[derive(Clone)]
pub struct PublicKey {
    key: PKey<Public>,
    raw: Vec<u8>,
}

impl PublicKey {
    /// Reads the plain bytes of a public key.
    ///
    /// # Errors
    ///
    /// Fails if they are no ML-DSA-65 public key.
    pub fn from_raw(raw: &[u8]) -> Result<Self, Failure> {
        let key = PKey::public_key_from_raw_bytes_ex(None, METHOD, None, raw)
            .or_fail(ErrorCode::Invalid, "this is no ML-DSA-65 public key")?;
        Ok(Self {
            key,
            raw: raw.to_vec(),
        })
    }

    /// Reads a public key in PEM form.
    ///
    /// # Errors
    ///
    /// Fails for damaged files, private keys and keys of another method.
    pub fn from_pem(pem: &[u8]) -> Result<Self, Failure> {
        let invalid = || Failure::new(ErrorCode::Invalid, "this is no ML-DSA-65 public key");
        let key = PKey::public_key_from_pem(pem)
            .ok()
            .filter(|key| key.is_a(METHOD))
            .ok_or_else(invalid)?;
        Self::from_raw(&key.raw_public_key().map_err(|_| invalid())?)
    }

    /// The public key in PEM form.
    ///
    /// # Errors
    ///
    /// Fails if the library cannot export the key.
    pub fn to_pem(&self) -> Result<Vec<u8>, Failure> {
        self.key
            .public_key_to_pem()
            .or_fail(ErrorCode::Unavailable, "cannot export the key")
    }

    /// The plain bytes.
    #[must_use]
    pub fn as_raw(&self) -> &[u8] {
        &self.raw
    }

    /// The short name of this key.
    #[must_use]
    pub fn fingerprint(&self) -> Fingerprint {
        let hash = sha256(&self.raw);
        Fingerprint(
            hash[..20]
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect(),
        )
    }

    /// Checks a signature. Any doubt counts as "no".
    #[must_use]
    pub fn verify(&self, purpose: Purpose, content: &[u8], signature: &[u8]) -> bool {
        Verifier::new_without_digest(&self.key)
            .and_then(|mut check| check.verify_oneshot(signature, &purpose.message(content)))
            .unwrap_or(false)
    }
}

impl fmt::Debug for PublicKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PublicKey({})", self.fingerprint())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_signature_fits_only_its_key_purpose_and_content() {
        let key = SigningKey::generate().unwrap();
        let public = key.public().unwrap();
        let signature = key.sign(Purpose::ImageApproval, b"image").unwrap();
        assert!(public.verify(Purpose::ImageApproval, b"image", &signature));
        assert!(!public.verify(Purpose::Identity, b"image", &signature));
        assert!(!public.verify(Purpose::ImageApproval, b"other", &signature));
        let stranger = SigningKey::generate().unwrap().public().unwrap();
        assert!(!stranger.verify(Purpose::ImageApproval, b"image", &signature));
        let mut damaged = signature;
        damaged[100] ^= 1;
        assert!(!public.verify(Purpose::ImageApproval, b"image", &damaged));
        assert!(!public.verify(Purpose::ImageApproval, b"image", b""));
    }

    #[test]
    fn keys_survive_a_round_trip_through_a_file() {
        let key = SigningKey::generate().unwrap();
        let again = SigningKey::from_pem(&key.to_pem().unwrap()).unwrap();
        let public = key.public().unwrap();
        let signature = again.sign(Purpose::Identity, b"x").unwrap();
        let read = PublicKey::from_pem(&public.to_pem().unwrap()).unwrap();
        assert!(read.verify(Purpose::Identity, b"x", &signature));
        assert_eq!(read.fingerprint(), public.fingerprint());
        Fingerprint::parse(&public.fingerprint().to_string()).unwrap();
    }

    #[test]
    fn private_foreign_and_damaged_keys_are_no_public_keys() {
        let private = SigningKey::generate().unwrap().to_pem().unwrap();
        let foreign = PKey::generate_ed25519().unwrap();
        let foreign_public = foreign.public_key_to_pem().unwrap();
        for pem in [private.as_slice(), &foreign_public, b"", b"nonsense"] {
            assert!(PublicKey::from_pem(pem).is_err());
        }
        let foreign_private = foreign.private_key_to_pem_pkcs8().unwrap();
        assert!(SigningKey::from_pem(&foreign_private).is_err());
        assert!(Fingerprint::parse("../../etc/passwd").is_err());
    }

    #[test]
    fn two_keys_are_never_the_same() {
        let one = SigningKey::generate().unwrap().public().unwrap();
        let two = SigningKey::generate().unwrap().public().unwrap();
        assert_ne!(one.fingerprint(), two.fingerprint());
    }
}
