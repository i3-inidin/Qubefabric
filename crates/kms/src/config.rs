//! Where the KMS is and how to recognize it.

use openssl::x509::X509;
use qf_types::{ErrorCode, Failure, OrFail};
use serde::{Deserialize, Serialize};

/// A KMS and the key to be used there. Contains no secret.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Kms {
    /// For example `https://kms.example.org:8200`.
    pub address: String,
    /// Certificates in PEM form. Only a server certificate issued by one of them
    /// is accepted. The authorities known to the system do not count.
    pub authority: String,
    /// Name of the key in the KMS that wraps the volume keys.
    pub key: String,
}

impl Kms {
    /// Checks all fields.
    ///
    /// # Errors
    ///
    /// Says what is wrong.
    pub fn check(&self) -> Result<(), Failure> {
        self.place()?;
        self.anchors()?;
        let plain = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_');
        if self.key.is_empty() || self.key.len() > 64 || !self.key.bytes().all(plain) {
            let text = "the name of the key may only contain letters, digits, - and _";
            return Err(Failure::new(ErrorCode::Invalid, text));
        }
        Ok(())
    }

    /// Host and port.
    pub(crate) fn place(&self) -> Result<(&str, u16), Failure> {
        let wrong = || {
            let text = "the address must look like https://kms.example.org:8200";
            Failure::new(ErrorCode::Invalid, text)
        };
        let rest = self.address.strip_prefix("https://").ok_or_else(wrong)?;
        // An IPv6 address stands in brackets.
        let (host, port) = match rest.strip_prefix('[') {
            Some(rest) => {
                let (host, port) = rest.split_once(']').ok_or_else(wrong)?;
                (host, port.strip_prefix(':'))
            }
            None => rest
                .split_once(':')
                .map_or((rest, None), |(host, port)| (host, Some(port))),
        };
        let plain = |byte: u8| byte.is_ascii_alphanumeric() || b".-:".contains(&byte);
        if host.is_empty() || !host.bytes().all(plain) {
            return Err(wrong());
        }
        let port = port.map_or(Ok(443), str::parse).map_err(|_| wrong())?;
        Ok((host, port))
    }

    pub(crate) fn anchors(&self) -> Result<Vec<X509>, Failure> {
        let found = X509::stack_from_pem(self.authority.as_bytes());
        let found = found.or_fail(ErrorCode::Invalid, "certificate of the KMS")?;
        if found.is_empty() {
            let text = "the file contains no certificate";
            return Err(Failure::new(ErrorCode::Invalid, text));
        }
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(address: &str) -> Option<(String, u16)> {
        let kms = Kms {
            address: address.to_owned(),
            authority: String::new(),
            key: String::new(),
        };
        let place = kms.place().ok()?;
        Some((place.0.to_owned(), place.1))
    }

    #[test]
    fn only_protected_addresses_are_accepted() {
        let some = |host: &str, port| Some((host.to_owned(), port));
        assert_eq!(place("https://kms.example:8200"), some("kms.example", 8200));
        assert_eq!(place("https://192.0.2.1"), some("192.0.2.1", 443));
        assert_eq!(
            place("https://[2001:db8::1]:8200"),
            some("2001:db8::1", 8200)
        );
        for wrong in [
            "http://kms.example:8200",
            "kms.example",
            "https://",
            "https://kms.example:port",
            "https://kms.example/path",
            "https://name@kms.example",
            "https://kms.example\r\nX: 1",
        ] {
            assert_eq!(place(wrong), None, "{wrong}");
        }
    }
}
