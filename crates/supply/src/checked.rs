//! Readers that compare a checksum at the very end of the data.

use std::io::{self, Read};

use qf_types::Digest;
use sha2::{Digest as _, Sha256};

/// Passes data through and fails instead of reporting the end of the data if
/// the checksum or the size does not match.
///
/// The check happens in the same pass in which the data is used. There is no
/// moment between check and use in which a file could be exchanged.
pub(crate) struct Checked<R> {
    inner: R,
    hasher: Option<Sha256>,
    expected: Digest,
    remaining: u64,
    exact: bool,
}

impl<R: Read> Checked<R> {
    /// Expects exactly `size` bytes with this checksum.
    pub(crate) fn exact(inner: R, expected: Digest, size: u64) -> Self {
        Self::new(inner, expected, size, true)
    }

    /// Expects this checksum and at most `limit` bytes.
    pub(crate) fn limited(inner: R, expected: Digest, limit: u64) -> Self {
        Self::new(inner, expected, limit, false)
    }

    fn new(inner: R, expected: Digest, remaining: u64, exact: bool) -> Self {
        Self {
            inner,
            hasher: Some(Sha256::new()),
            expected,
            remaining,
            exact,
        }
    }
}

impl<R: Read> Read for Checked<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        let Some(hasher) = self.hasher.as_mut() else {
            return Ok(0); // The end was already reached and verified.
        };
        let count = self.inner.read(buffer)?;
        if count > 0 {
            self.remaining = self
                .remaining
                .checked_sub(count as u64)
                .ok_or_else(|| io::Error::other("content is larger than announced"))?;
            hasher.update(&buffer[..count]);
            return Ok(count);
        }
        if self.exact && self.remaining > 0 {
            return Err(io::Error::other("content is shorter than announced"));
        }
        let actual = Digest::from_sha256(hasher.clone().finalize().into());
        if actual != self.expected {
            return Err(io::Error::other(format!(
                "content does not match {}",
                self.expected
            )));
        }
        self.hasher = None;
        Ok(0)
    }
}

/// The unpacked content of one image layer, a tar archive.
///
/// What has been read is only proven after [`LayerReader::finish`] succeeds.
pub struct LayerReader(pub(crate) Box<dyn Read>);

impl LayerReader {
    /// Reads the rest and confirms the checksums.
    ///
    /// # Errors
    ///
    /// Fails if the layer is damaged, incomplete or was exchanged. Everything
    /// taken from this layer must then be discarded.
    pub fn finish(mut self) -> io::Result<()> {
        io::copy(&mut self.0, &mut io::sink()).map(|_| ())
    }
}

impl Read for LayerReader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.0.read(buffer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn digest_of(data: &[u8]) -> Digest {
        Digest::from_sha256(Sha256::digest(data).into())
    }

    fn read_all(mut reader: impl Read) -> io::Result<Vec<u8>> {
        let mut data = Vec::new();
        reader.read_to_end(&mut data).map(|_| data)
    }

    #[test]
    fn matching_content_passes_unchanged() {
        let reader = Checked::exact(&b"cube"[..], digest_of(b"cube"), 4);
        assert_eq!(read_all(reader).unwrap(), b"cube");
    }

    #[test]
    fn changed_short_and_long_content_is_refused() {
        let digest = digest_of(b"cube");
        for (data, size) in [(&b"cubE"[..], 4), (&b"cub"[..], 4), (&b"cube!"[..], 4)] {
            assert!(read_all(Checked::exact(data, digest, size)).is_err());
        }
    }

    #[test]
    fn a_limit_stops_oversized_content_even_with_a_matching_checksum() {
        let data = [0_u8; 100];
        assert!(read_all(Checked::limited(&data[..], digest_of(&data), 99)).is_err());
        assert!(read_all(Checked::limited(&data[..], digest_of(&data), 100)).is_ok());
    }
}
