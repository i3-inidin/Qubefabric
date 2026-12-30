//! Secrets of this server on its disk.

use qf_chip::{Chip, seal, unseal};
use qf_crypto::secret::{protect, reveal};
use qf_types::{ErrorCode, Failure};
use serde::{Deserialize, Serialize};

/// A secret as it is stored.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum Hidden {
    /// There is no security chip. Whoever copies the file has the secret.
    Plain(#[serde(with = "qf_crypto::bytes")] Vec<u8>),
    /// Only the security chip of this server opens the key it is encrypted with.
    #[serde(rename_all = "camelCase")]
    Sealed {
        #[serde(with = "qf_crypto::bytes")]
        key: Vec<u8>,
        #[serde(with = "qf_crypto::bytes")]
        data: Vec<u8>,
    },
}

impl Hidden {
    /// Hides a secret as well as this server can.
    pub fn new(secret: &[u8]) -> Result<Self, Failure> {
        // Whether the chip may be used was decided at the installation.
        if !qf_quorum::read()?.protected {
            return Ok(Self::Plain(secret.to_vec()));
        }
        let key = qf_crypto::random_key()?;
        Ok(Self::Sealed {
            key: seal(&mut Chip::device()?, &key)?,
            data: protect(&key, secret)?,
        })
    }

    /// The secret.
    pub fn open(self) -> Result<Vec<u8>, Failure> {
        match self {
            Self::Plain(secret) => Ok(secret),
            Self::Sealed { key, data } => {
                let key = unseal(&mut Chip::device()?, &key)?;
                let wrong = |_| Failure::new(ErrorCode::Invalid, "a stored secret is damaged");
                reveal(&key.try_into().map_err(wrong)?, &data)
            }
        }
    }

    /// Whether a copy of the file is worthless elsewhere.
    pub const fn is_sealed(&self) -> bool {
        matches!(self, Self::Sealed { .. })
    }
}
