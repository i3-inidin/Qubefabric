//! Certificates for websites. They come from authorities that browsers know, so
//! their methods are the usual ones and not ours.

use openssl::asn1::Asn1Time;
use openssl::pkey::{PKey, Private};
use openssl::x509::X509;
use qf_types::{ErrorCode, Failure, OrFail};

const DAY: i64 = 24 * 60 * 60;

/// A certificate for one or more names, with those that vouch for it.
pub struct Certificate {
    chain: Vec<X509>,
}

impl Certificate {
    /// Reads a chain in PEM form. The certificate itself comes first.
    ///
    /// # Errors
    ///
    /// `Invalid` if there is none.
    pub fn from_pem(text: &[u8]) -> Result<Self, Failure> {
        let what = "this is no certificate in PEM form";
        let chain = X509::stack_from_pem(text).or_fail(ErrorCode::Invalid, what)?;
        if chain.is_empty() {
            return Err(Failure::new(ErrorCode::Invalid, what));
        }
        Ok(Self { chain })
    }

    /// Checks that this private key, in PEM form without a passphrase, belongs
    /// to the certificate.
    ///
    /// # Errors
    ///
    /// `Invalid` if it does not.
    pub fn check_key(&self, text: &[u8]) -> Result<(), Failure> {
        let what = "this is no private key in PEM form without a passphrase";
        // Whoever expects a passphrase would otherwise wait for one.
        let key: PKey<Private> = PKey::private_key_from_pem_callback(text, |_| Ok(0))
            .or_fail(ErrorCode::Invalid, what)?;
        let public = self.chain[0].public_key();
        if public.is_ok_and(|public| public.public_eq(&key)) {
            return Ok(());
        }
        let text = "the private key does not belong to the certificate";
        Err(Failure::new(ErrorCode::Invalid, text))
    }

    /// Whether browsers accept it for this name.
    #[must_use]
    pub fn covers(&self, name: &str) -> bool {
        let names = self.chain[0].subject_alt_names();
        names.into_iter().flatten().any(|other| {
            let Some(other) = other.dnsname().map(str::to_ascii_lowercase) else {
                return false;
            };
            match other.strip_prefix("*.") {
                // A star stands for exactly one part.
                Some(end) => name.split_once('.').is_some_and(|(_, rest)| rest == end),
                None => other == name,
            }
        })
    }

    /// For how many full days it is still valid. Negative if it has expired,
    /// `None` before it begins.
    ///
    /// # Errors
    ///
    /// Fails if it names no date.
    pub fn days_left(&self) -> Result<Option<i64>, Failure> {
        let what = "validity of the certificate";
        let dates = || {
            let now = Asn1Time::days_from_now(0)?;
            let begins = now.diff(self.chain[0].not_before())?;
            let left = now.diff(self.chain[0].not_after())?;
            let seconds = |diff: &openssl::asn1::TimeDiff| {
                i64::from(diff.days) * DAY + i64::from(diff.secs)
            };
            Ok::<_, openssl::error::ErrorStack>((seconds(&begins), seconds(&left)))
        };
        let (begins, left) = dates().or_fail(ErrorCode::Invalid, what)?;
        Ok((begins <= 0).then(|| left.div_euclid(DAY)))
    }

    /// Who has issued it, for people.
    #[must_use]
    pub fn issuer(&self) -> String {
        let name = self.chain[0].issuer_name();
        let words = name.entries().filter_map(|entry| entry.data().to_string().ok());
        words.collect::<Vec<_>>().join(", ")
    }
}
