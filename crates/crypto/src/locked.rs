//! A signing key in a file that is worthless without its passphrase.

use openssl::kdf::argon2id;
use openssl::rand::rand_bytes;
use openssl::symm::{Cipher, decrypt_aead, encrypt_aead};
use qf_types::{ErrorCode, Failure, OrFail};

use crate::{SigningKey, hex};

/// First line of the file. It also fixes all parameters below.
const HEADER: &str = "qubefabric-prototype-personal-key-1";
/// Every guess at the passphrase costs this much memory, in KiB, and rounds.
const MEMORY: u32 = 64 * 1024;
const ROUNDS: u32 = 3;
/// Shorter passphrases are refused when a key is created.
const SHORTEST: usize = 12;

impl SigningKey {
    /// Encrypts the key with a passphrase, as text for a file.
    ///
    /// # Errors
    ///
    /// Fails for a passphrase of less than 12 characters.
    pub fn lock(&self, passphrase: &str) -> Result<String, Failure> {
        let what = "cannot protect the key";
        if passphrase.chars().count() < SHORTEST {
            let text = format!("the passphrase needs at least {SHORTEST} characters");
            return Err(Failure::new(ErrorCode::Invalid, text));
        }
        let (mut salt, mut nonce, mut tag) = ([0; 16], [0; 12], [0; 16]);
        rand_bytes(&mut salt).or_fail(ErrorCode::Unavailable, what)?;
        rand_bytes(&mut nonce).or_fail(ErrorCode::Unavailable, what)?;
        let data = encrypt_aead(
            Cipher::aes_256_gcm(),
            &stretch(passphrase, &salt)?,
            Some(&nonce),
            HEADER.as_bytes(),
            &self.to_pem()?,
            &mut tag,
        )
        .or_fail(ErrorCode::Unavailable, what)?;
        let parts = [&salt[..], &nonce, &tag, &data].map(hex).join("\n");
        Ok(format!("{HEADER}\n{parts}\n"))
    }

    /// Opens a key protected by [`SigningKey::lock`].
    ///
    /// # Errors
    ///
    /// Fails for a wrong passphrase and for a changed file. The two cannot be
    /// told apart.
    pub fn unlock(file: &str, passphrase: &str) -> Result<Self, Failure> {
        let unknown = || Failure::new(ErrorCode::Invalid, "this is no personal key");
        let mut lines = file.lines();
        if lines.next() != Some(HEADER) {
            return Err(unknown());
        }
        let parts: Vec<Vec<u8>> = lines
            .map(unhex)
            .collect::<Option<_>>()
            .ok_or_else(unknown)?;
        let [salt, nonce, tag, data] = parts.as_slice() else {
            return Err(unknown());
        };
        if salt.len() != 16 || nonce.len() != 12 || tag.len() != 16 {
            return Err(unknown());
        }
        let key = stretch(passphrase, salt)?;
        let aad = HEADER.as_bytes();
        decrypt_aead(Cipher::aes_256_gcm(), &key, Some(nonce), aad, data, tag)
            .map_err(|_| Failure::new(ErrorCode::Denied, "wrong passphrase or damaged key"))
            .and_then(|pem| Self::from_pem(&pem))
    }
}

/// Turns a passphrase into a key. Deliberately slow, to make guessing hard.
fn stretch(passphrase: &str, salt: &[u8]) -> Result<[u8; 32], Failure> {
    let mut key = [0; 32];
    let words = passphrase.as_bytes();
    argon2id(None, words, salt, None, None, ROUNDS, 1, MEMORY, &mut key)
        .or_fail(ErrorCode::Unavailable, "cannot use the passphrase")?;
    Ok(key)
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    let digit = |byte: u8| char::from(byte).to_digit(16);
    text.as_bytes()
        .chunks(2)
        .map(|pair| match *pair {
            [high, low] => u8::try_from(digit(high)? * 16 + digit(low)?).ok(),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Purpose;

    #[test]
    fn only_the_right_passphrase_opens_an_unchanged_file() {
        let key = SigningKey::generate().unwrap();
        let file = key.lock("correct horse battery").unwrap();
        assert!(!file.contains("PRIVATE KEY"));
        let again = SigningKey::unlock(&file, "correct horse battery").unwrap();
        let signature = again.sign(Purpose::SignIn, b"x").unwrap();
        let public = key.public().unwrap();
        assert!(public.verify(Purpose::SignIn, b"x", &signature));
        assert!(SigningKey::unlock(&file, "correct horse batterY").is_err());
        let end = if file.ends_with("0\n") { "1\n" } else { "0\n" };
        let changed = format!("{}{end}", &file[..file.len() - 2]);
        assert!(SigningKey::unlock(&changed, "correct horse battery").is_err());
        assert!(SigningKey::unlock("nonsense", "correct horse battery").is_err());
        assert!(key.lock("short").is_err());
    }
}
