//! Keys and signatures as short text (Base64) in JSON documents.
//!
//! For use as `#[serde(with = "qf_crypto::bytes")]`.

use openssl::base64::{decode_block, encode_block};
use openssl::sha::sha1;
use serde::de::Error;
use serde::{Deserialize, Deserializer, Serializer};

/// The form used in web addresses and by passkeys, without padding.
#[must_use]
pub fn web_text(bytes: &[u8]) -> String {
    let text = encode_block(bytes).replace('+', "-").replace('/', "_");
    text.trim_end_matches('=').to_owned()
}

/// What a web server stores of a password. It is a weak form, without any salt, but
/// the only one that Envoy knows.
#[must_use]
pub fn visitor_mark(password: &str) -> String {
    format!("{{SHA}}{}", encode_block(&sha1(password.as_bytes())))
}

/// The usual form.
#[must_use]
pub fn text(bytes: &[u8]) -> String {
    encode_block(bytes)
}

/// The bytes of a text in the usual form, or nothing if it is none.
#[must_use]
pub fn read(text: &str) -> Option<Vec<u8>> {
    decode_block(text).ok()
}

/// Writes bytes as text.
///
/// # Errors
///
/// Fails if the serializer does.
pub fn serialize<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&text(bytes))
}

/// Reads bytes from text.
///
/// # Errors
///
/// Fails if the text is no Base64.
pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
    let encoded = String::deserialize(deserializer)?;
    // The library's own message is left out. It could describe the content.
    decode_block(&encoded).map_err(|_| D::Error::custom("this is no Base64"))
}
