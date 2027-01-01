//! Who can open the encrypted part of a backup.

use qf_crypto::secret::{from_passphrase, protect, reveal};
use qf_kms::Wrapped;
use qf_types::{ErrorCode, Failure};
use serde::{Deserialize, Serialize};

/// The key of the encrypted part, in protected form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Holder {
    /// The KMS opens it.
    Kms(Wrapped),
    /// Whoever knows a passphrase does.
    Passphrase(Locked),
}

/// A key that was encrypted with a passphrase.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Locked {
    #[serde(with = "qf_crypto::bytes")]
    salt: Vec<u8>,
    #[serde(with = "qf_crypto::bytes")]
    data: Vec<u8>,
}

impl Holder {
    /// Protects a key with a passphrase.
    ///
    /// # Errors
    ///
    /// Fails if the library refuses.
    pub fn with_passphrase(key: &[u8], passphrase: &[u8]) -> Result<Self, Failure> {
        let salt = qf_crypto::random_key()?.to_vec();
        let data = protect(&from_passphrase(passphrase, &salt)?, key)?;
        Ok(Self::Passphrase(Locked { salt, data }))
    }

    /// Opens it with the passphrase.
    ///
    /// # Errors
    ///
    /// `Denied` with another one.
    pub fn open_with(&self, passphrase: &[u8]) -> Result<Vec<u8>, Failure> {
        let Self::Passphrase(locked) = self else {
            let text = "this is not protected with a passphrase";
            return Err(Failure::new(ErrorCode::Invalid, text));
        };
        let key = from_passphrase(passphrase, &locked.salt)?;
        reveal(&key, &locked.data)
            .map_err(|_| Failure::new(ErrorCode::Denied, "this is not the passphrase"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_passphrase_opens_it() {
        let holder = Holder::with_passphrase(b"key", b"good words").unwrap();
        let text = serde_json::to_string(&holder).unwrap();
        let again: Holder = serde_json::from_str(&text).unwrap();
        assert_eq!(again.open_with(b"good words").unwrap(), b"key");
        assert!(again.open_with(b"other words").is_err());
    }
}
