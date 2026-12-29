//! Checksums that bind a name to exact content.

use crate::Malformed;

/// A SHA-256 checksum, written as `sha256:` and 64 lowercase hex digits.
///
/// Other methods are rejected until they are deliberately added. There is only
/// one spelling, so equal content always compares equal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Digest([u8; 32]);

impl Digest {
    const PREFIX: &'static str = "sha256:";

    /// Wraps an already calculated SHA-256 value.
    #[must_use]
    pub const fn from_sha256(value: [u8; 32]) -> Self {
        Self(value)
    }

    /// Reads the written form.
    ///
    /// # Errors
    ///
    /// Returns [`Malformed`] for another method, a wrong length or characters
    /// other than `0-9` and `a-f`.
    pub fn parse(text: &str) -> Result<Self, Malformed> {
        let hex = text
            .strip_prefix(Self::PREFIX)
            .ok_or(Malformed("digest must start with sha256:"))?
            .as_bytes();
        if hex.len() != 64 {
            return Err(Malformed("digest must have 64 hex digits"));
        }
        let mut value = [0_u8; 32];
        for (target, [high, low]) in value.iter_mut().zip(hex.as_chunks::<2>().0) {
            *target = (nibble(*high)? << 4) | nibble(*low)?;
        }
        Ok(Self(value))
    }

    /// The 64 hex digits without the method name, safe as a file name.
    #[must_use]
    pub fn hex(&self) -> String {
        self.0.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    /// The raw 32 bytes.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

fn nibble(digit: u8) -> Result<u8, Malformed> {
    match digit {
        b'0'..=b'9' => Ok(digit - b'0'),
        b'a'..=b'f' => Ok(digit - b'a' + 10),
        _ => Err(Malformed("digest may only contain 0-9 and a-f")),
    }
}

impl std::fmt::Display for Digest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}{}", Self::PREFIX, self.hex())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EMPTY: &str = "sha256:e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

    #[test]
    fn written_form_survives_a_round_trip() {
        let digest = Digest::parse(EMPTY).unwrap();
        assert_eq!(digest.as_bytes()[..3], [0xe3, 0xb0, 0xc4]);
        assert_eq!(digest.to_string(), EMPTY);
        assert_eq!(Digest::from_sha256(*digest.as_bytes()), digest);
    }

    #[test]
    fn rejects_other_methods_lengths_and_spellings() {
        let short = &EMPTY[..EMPTY.len() - 1];
        let long = format!("{EMPTY}0");
        let upper = EMPTY.replace('e', "E");
        let other = EMPTY.replace("sha256", "md5");
        let multibyte = format!("sha256:{}", "ä".repeat(32));
        for text in ["", "sha256:", short, &long, &upper, &other, &multibyte] {
            assert!(Digest::parse(text).is_err(), "accepted {text:?}");
        }
    }
}
