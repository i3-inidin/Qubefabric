//! Certificates for websites. They come from authorities that browsers know, so
//! their methods are the usual ones and not ours.

use openssl::asn1::Asn1Time;
use openssl::pkey::{Id, PKey, Private};
use openssl::x509::X509;
use qf_types::{ErrorCode, Failure, OrFail, printable};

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
        let refuse = |text| Err(Failure::new(ErrorCode::Invalid, text));
        let public = self.chain[0].public_key();
        if !public.is_ok_and(|public| public.public_eq(&key)) {
            return refuse("the private key does not belong to the certificate");
        }
        match key.id() {
            Id::EC => Ok(()),
            Id::RSA if key.bits() >= 2048 => Ok(()),
            _ => refuse("browsers accept only ECDSA and RSA with 2048 bits or more"),
        }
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
            let seconds =
                |diff: &openssl::asn1::TimeDiff| i64::from(diff.days) * DAY + i64::from(diff.secs);
            Ok::<_, openssl::error::ErrorStack>((seconds(&begins), seconds(&left)))
        };
        let (begins, left) = dates().or_fail(ErrorCode::Invalid, what)?;
        Ok((begins <= 0).then(|| left.div_euclid(DAY)))
    }

    /// Whether only the last third of its validity is left. That is the time to
    /// fetch the next one.
    ///
    /// # Errors
    ///
    /// Fails if it names no date.
    pub fn is_ending(&self) -> Result<bool, Failure> {
        let what = "validity of the certificate";
        let certificate = &self.chain[0];
        let whole = certificate.not_before().diff(certificate.not_after());
        let whole = whole.or_fail(ErrorCode::Invalid, what)?;
        let whole = i64::from(whole.days) * DAY + i64::from(whole.secs);
        let left = Asn1Time::days_from_now(0).and_then(|now| now.diff(certificate.not_after()));
        let left = left.or_fail(ErrorCode::Invalid, what)?;
        let left = i64::from(left.days) * DAY + i64::from(left.secs);
        Ok(left * 3 < whole)
    }

    /// When it expires, in seconds since 1970.
    ///
    /// # Errors
    ///
    /// Fails if it names no date after that.
    pub fn expires(&self) -> Result<u64, Failure> {
        let what = "end of the certificate";
        let since = || Asn1Time::from_unix(0)?.diff(self.chain[0].not_after());
        let since = since().or_fail(ErrorCode::Invalid, what)?;
        let seconds = i64::from(since.days) * DAY + i64::from(since.secs);
        u64::try_from(seconds).or_fail(ErrorCode::Invalid, what)
    }

    /// Who has issued it, for people.
    #[must_use]
    pub fn issuer(&self) -> String {
        let entries = self.chain[0].issuer_name().entries();
        let words = entries.filter_map(|entry| entry.data().to_string().ok());
        // The words come from a stranger and are shown to a person.
        printable(&words.collect::<Vec<_>>().join(", ")).replace('\n', " ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openssl::ec::{EcGroup, EcKey};
    use openssl::hash::MessageDigest;
    use openssl::nid::Nid;
    use openssl::x509::X509NameBuilder;
    use openssl::x509::extension::SubjectAlternativeName;

    fn key() -> PKey<Private> {
        let group = EcGroup::from_curve_name(Nid::X9_62_PRIME256V1).unwrap();
        PKey::from_ec_key(EcKey::generate(&group).unwrap()).unwrap()
    }

    fn issue(key: &PKey<Private>, days: u32) -> Certificate {
        let mut name = X509NameBuilder::new().unwrap();
        name.append_entry_by_text("CN", "Test").unwrap();
        let name = name.build();
        let mut new = X509::builder().unwrap();
        new.set_version(2).unwrap();
        new.set_issuer_name(&name).unwrap();
        new.set_pubkey(key).unwrap();
        new.set_not_before(&Asn1Time::days_from_now(0).unwrap())
            .unwrap();
        new.set_not_after(&Asn1Time::days_from_now(days).unwrap())
            .unwrap();
        let mut names = SubjectAlternativeName::new();
        names.dns("www.example.org").dns("*.shop.example.org");
        let names = names.build(&new.x509v3_context(None, None)).unwrap();
        new.append_extension(names).unwrap();
        new.sign(key, MessageDigest::sha256()).unwrap();
        Certificate::from_pem(&new.build().to_pem().unwrap()).unwrap()
    }

    #[test]
    fn it_counts_for_its_own_names_only() {
        let certificate = issue(&key(), 30);
        for name in ["www.example.org", "a.shop.example.org"] {
            assert!(certificate.covers(name), "{name}");
        }
        for name in ["example.org", "shop.example.org", "a.b.shop.example.org"] {
            assert!(!certificate.covers(name), "{name}");
        }
        assert_eq!(certificate.issuer(), "Test");
        assert!(matches!(certificate.days_left(), Ok(Some(29 | 30))));
        assert!(!certificate.is_ending().unwrap());
        let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_secs();
        let left = certificate.expires().unwrap() - now;
        assert!(left.abs_diff(30 * 24 * 60 * 60) < 60, "{left}");
    }

    #[test]
    fn only_its_own_key_is_accepted() {
        let own = key();
        let certificate = issue(&own, 30);
        let pem = |key: &PKey<Private>| key.private_key_to_pem_pkcs8().unwrap();
        assert!(certificate.check_key(&pem(&own)).is_ok());
        assert!(certificate.check_key(&pem(&key())).is_err());
        assert!(certificate.check_key(b"nothing").is_err());
        assert!(Certificate::from_pem(b"nothing").is_err());
    }
}
