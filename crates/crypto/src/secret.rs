//! Protects a small file with a key that lies somewhere else.

use openssl::pkcs5::scrypt;
use openssl::rand::rand_bytes;
use openssl::symm::{Cipher, decrypt_aead, encrypt_aead};
use qf_types::{ErrorCode, Failure, OrFail};

/// Makes each guess at a passphrase cost about 64 MiB and a fraction of a second.
const ROUNDS: u64 = 1 << 16;
const MOST_MEMORY: u64 = 128 * 1024 * 1024;
const NONCE: usize = 12;
const TAG: usize = 16;

/// Encrypts data with AES-256-GCM. A key must only be used for one file.
///
/// # Errors
///
/// Fails if the library refuses.
pub fn protect(key: &[u8; 32], data: &[u8]) -> Result<Vec<u8>, Failure> {
    let what = "cannot encrypt";
    let (mut nonce, mut tag) = ([0; NONCE], [0; TAG]);
    rand_bytes(&mut nonce).or_fail(ErrorCode::Unavailable, what)?;
    let cipher = Cipher::aes_256_gcm();
    let hidden = encrypt_aead(cipher, key, Some(&nonce), &[], data, &mut tag);
    let hidden = hidden.or_fail(ErrorCode::Unavailable, what)?;
    Ok([&nonce[..], &tag, &hidden].concat())
}

/// Derives a key from a passphrase. `salt` is random and not secret.
///
/// # Errors
///
/// Fails if the library refuses.
pub fn from_passphrase(passphrase: &[u8], salt: &[u8]) -> Result<[u8; 32], Failure> {
    let mut key = [0; 32];
    scrypt(passphrase, salt, ROUNDS, 8, 1, MOST_MEMORY, &mut key)
        .or_fail(ErrorCode::Unavailable, "cannot use the passphrase")?;
    Ok(key)
}

/// Opens what [`protect`] has returned.
///
/// # Errors
///
/// `Denied` with another key, or if something was changed.
pub fn reveal(key: &[u8; 32], hidden: &[u8]) -> Result<Vec<u8>, Failure> {
    let damaged = || Failure::new(ErrorCode::Denied, "wrong key or damaged file");
    let (nonce, rest) = hidden.split_at_checked(NONCE).ok_or_else(damaged)?;
    let (tag, data) = rest.split_at_checked(TAG).ok_or_else(damaged)?;
    let cipher = Cipher::aes_256_gcm();
    decrypt_aead(cipher, key, Some(nonce), &[], data, tag).map_err(|_| damaged())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_same_key_opens_unchanged_data() {
        let mut hidden = protect(&[7; 32], b"content").unwrap();
        assert_eq!(reveal(&[7; 32], &hidden).unwrap(), b"content");
        assert!(reveal(&[8; 32], &hidden).is_err());
        hidden[20] ^= 1;
        assert!(reveal(&[7; 32], &hidden).is_err());
        assert!(reveal(&[7; 32], &hidden[..5]).is_err());
    }
}
