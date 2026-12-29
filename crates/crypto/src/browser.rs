//! Keys that live in a browser or in a passkey.
//!
//! Browsers and passkeys do not offer signatures that withstand quantum computers
//! yet. These keys only prove who somebody is at this moment, which nobody can
//! forge afterwards with a recording.

use openssl::bn::BigNum;
use openssl::ecdsa::EcdsaSig;
use openssl::hash::MessageDigest;
use openssl::nid::Nid;
use openssl::pkey::{PKey, Public};
use openssl::sign::Verifier;
use qf_types::{ErrorCode, Failure};

/// Shortest accepted RSA key, in bytes. Older security chips know nothing else.
const RSA_BYTES: u32 = 256;

/// A public key of a browser or a passkey: P-256 or RSA, with SHA-256.
#[derive(Debug, Clone)]
pub struct BrowserKey {
    key: PKey<Public>,
    curve: bool,
}

impl BrowserKey {
    /// Reads the form in which browsers export public keys (SPKI, DER).
    ///
    /// # Errors
    ///
    /// Fails for every other kind of key.
    pub fn from_der(der: &[u8]) -> Result<Self, Failure> {
        let wrong = || Failure::new(ErrorCode::Invalid, "this kind of passkey is not supported");
        let key = PKey::public_key_from_der(der).map_err(|_| wrong())?;
        let curve = key
            .ec_key()
            .is_ok_and(|key| key.group().curve_name() == Some(Nid::X9_62_PRIME256V1));
        let rsa = key.rsa().is_ok_and(|key| key.size() >= RSA_BYTES);
        (curve || rsa)
            .then_some(Self { key, curve })
            .ok_or_else(wrong)
    }

    /// Checks a signature over exactly these bytes. Any doubt counts as "no".
    #[must_use]
    pub fn verify(&self, content: &[u8], signature: &[u8]) -> bool {
        let check = |signature: &[u8]| {
            Verifier::new(MessageDigest::sha256(), &self.key)
                .and_then(|mut check| check.verify_oneshot(signature, content))
                .unwrap_or(false)
        };
        // Passkeys write the two numbers of a signature as DER, browsers as 64
        // plain bytes.
        check(signature) || (self.curve && plain(signature).is_some_and(|der| check(&der)))
    }
}

fn plain(signature: &[u8]) -> Option<Vec<u8>> {
    let (r, s) = signature
        .split_at_checked(32)
        .filter(|(_, s)| s.len() == 32)?;
    let number = |bytes| BigNum::from_slice(bytes).ok();
    let signature = EcdsaSig::from_private_components(number(r)?, number(s)?).ok()?;
    signature.to_der().ok()
}

#[cfg(test)]
mod tests {
    use openssl::ec::{EcGroup, EcKey};
    use openssl::rsa::Rsa;
    use openssl::sign::Signer;

    use super::*;

    #[test]
    fn both_forms_of_a_signature_are_understood() {
        let group = EcGroup::from_curve_name(Nid::X9_62_PRIME256V1).unwrap();
        let key = PKey::from_ec_key(EcKey::generate(&group).unwrap()).unwrap();
        let public = BrowserKey::from_der(&key.public_key_to_der().unwrap()).unwrap();
        let mut signer = Signer::new(MessageDigest::sha256(), &key).unwrap();
        let der = signer.sign_oneshot_to_vec(b"content").unwrap();
        let numbers = EcdsaSig::from_der(&der).unwrap();
        let mut plain = numbers.r().to_vec_padded(32).unwrap();
        plain.extend(numbers.s().to_vec_padded(32).unwrap());
        for signature in [&der, &plain] {
            assert!(public.verify(b"content", signature));
            assert!(!public.verify(b"other", signature));
        }
        assert!(!public.verify(b"content", b""));
        assert!(!public.verify(b"content", &[0; 64]));
    }

    #[test]
    fn weak_and_other_keys_are_refused() {
        let short = PKey::from_rsa(Rsa::generate(1024).unwrap()).unwrap();
        assert!(BrowserKey::from_der(&short.public_key_to_der().unwrap()).is_err());
        let other = PKey::generate_ed25519().unwrap();
        assert!(BrowserKey::from_der(&other.public_key_to_der().unwrap()).is_err());
        assert!(BrowserKey::from_der(b"nonsense").is_err());
    }
}
