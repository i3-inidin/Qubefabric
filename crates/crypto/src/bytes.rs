//! Keys and signatures as short text (Base64) in JSON documents.
//!
//! For use as `#[serde(with = "qf_crypto::bytes")]`.

use openssl::base64::{decode_block, encode_block};
use serde::de::Error;
use serde::{Deserialize, Deserializer, Serializer};

/// Writes bytes as text.
///
/// # Errors
///
/// Fails if the serializer does.
pub fn serialize<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&encode_block(bytes))
}

/// Reads bytes from text.
///
/// # Errors
///
/// Fails if the text is no Base64.
pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
    let text = String::deserialize(deserializer)?;
    // The library's own message is left out. It could describe the content.
    decode_block(&text).map_err(|_| D::Error::custom("this is no Base64"))
}
