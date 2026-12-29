//! How the server proves itself to the KMS.

use openssl::asn1::Asn1Time;
use openssl::bn::{BigNum, MsbOption};
use openssl::ec::{EcGroup, EcKey};
use openssl::error::ErrorStack;
use openssl::hash::MessageDigest;
use openssl::nid::Nid;
use openssl::pkey::{PKey, Private};
use openssl::x509::extension::{BasicConstraints, ExtendedKeyUsage, KeyUsage};
use openssl::x509::{X509, X509NameBuilder};
use qf_types::{ErrorCode, Failure, OrFail};

/// Validity of the certificate in days. The KMS ends the access, not this date.
const DAYS: u32 = 3650;

/// A key and a certificate that contains its public part.
///
/// The certificate is signed by the key itself. The KMS is told to accept
/// exactly this one, so no further authority is involved. The method is ECDSA
/// with P-256, because no KMS accepts anything stronger against quantum
/// computers today.
#[derive(Clone)]
pub struct Credential {
    pub(crate) key: PKey<Private>,
    pub(crate) certificate: X509,
}

impl Credential {
    /// Creates a new one.
    ///
    /// # Errors
    ///
    /// Fails if the library refuses.
    pub fn generate() -> Result<Self, Failure> {
        create().or_fail(
            ErrorCode::Unavailable,
            "cannot create the access to the KMS",
        )
    }

    /// Both parts as text. **Secret.**
    ///
    /// # Errors
    ///
    /// Fails if the library refuses.
    pub fn to_pem(&self) -> Result<Vec<u8>, Failure> {
        let both = self.key.private_key_to_pem_pkcs8().and_then(|mut text| {
            text.extend(self.certificate.to_pem()?);
            Ok(text)
        });
        both.or_fail(ErrorCode::Unavailable, "cannot write the access to the KMS")
    }

    /// Reads what [`Credential::to_pem`] has written.
    ///
    /// # Errors
    ///
    /// Fails for anything else.
    pub fn from_pem(text: &[u8]) -> Result<Self, Failure> {
        let what = "the access to the KMS is damaged";
        Ok(Self {
            key: PKey::private_key_from_pem(text).or_fail(ErrorCode::Invalid, what)?,
            certificate: X509::from_pem(text).or_fail(ErrorCode::Invalid, what)?,
        })
    }

    /// The certificate for the administrator of the KMS. Not secret.
    ///
    /// # Errors
    ///
    /// Fails if the library refuses.
    pub fn certificate(&self) -> Result<String, Failure> {
        let what = "cannot write the certificate";
        let text = self.certificate.to_pem();
        String::from_utf8(text.or_fail(ErrorCode::Unavailable, what)?)
            .or_fail(ErrorCode::Unavailable, what)
    }
}

fn create() -> Result<Credential, ErrorStack> {
    let group = EcGroup::from_curve_name(Nid::X9_62_PRIME256V1)?;
    let key = PKey::from_ec_key(EcKey::generate(&group)?)?;
    let mut name = X509NameBuilder::new()?;
    name.append_entry_by_text("CN", "qubefabric-server")?;
    let name = name.build();
    let mut number = BigNum::new()?;
    number.rand(128, MsbOption::MAYBE_ZERO, false)?;
    let number = number.to_asn1_integer()?;
    let (from, to) = (Asn1Time::days_from_now(0)?, Asn1Time::days_from_now(DAYS)?);

    let mut builder = X509::builder()?;
    builder.set_version(2)?;
    builder.set_serial_number(&number)?;
    builder.set_subject_name(&name)?;
    builder.set_issuer_name(&name)?;
    builder.set_not_before(&from)?;
    builder.set_not_after(&to)?;
    builder.set_pubkey(&key)?;
    builder.append_extension(BasicConstraints::new().critical().build()?)?;
    builder.append_extension(KeyUsage::new().critical().digital_signature().build()?)?;
    builder.append_extension(ExtendedKeyUsage::new().client_auth().build()?)?;
    builder.sign(&key, MessageDigest::sha256())?;
    Ok(Credential {
        key,
        certificate: builder.build(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_survives_storage_and_the_public_part_holds_no_secret() {
        let credential = Credential::generate().unwrap();
        let again = Credential::from_pem(&credential.to_pem().unwrap()).unwrap();
        let certificate = credential.certificate().unwrap();
        assert_eq!(again.certificate().unwrap(), certificate);
        assert!(!certificate.contains("PRIVATE"));
        assert!(again.certificate.verify(&again.key).unwrap());
        assert!(Credential::from_pem(certificate.as_bytes()).is_err());
    }
}
