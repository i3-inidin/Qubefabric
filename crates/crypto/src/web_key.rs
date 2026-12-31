//! Keys for authorities that issue certificates for websites. Their methods are
//! the usual ones of the web and not ours.

use openssl::bn::{BigNum, BigNumContext};
use openssl::ec::{EcGroup, EcKey};
use openssl::ecdsa::EcdsaSig;
use openssl::hash::MessageDigest;
use openssl::nid::Nid;
use openssl::pkey::{PKey, Private};
use openssl::sha::sha256;
use openssl::stack::Stack;
use openssl::x509::extension::SubjectAlternativeName;
use openssl::x509::{X509NameBuilder, X509ReqBuilder};
use qf_types::{ErrorCode, Failure, OrFail};

use crate::bytes::web_text;

const WHAT: &str = "cannot use the key for certificates";
/// Bytes of one number on the curve P-256.
const SIZE: i32 = 32;

/// The key with which an authority recognizes this server.
pub struct WebKey(EcKey<Private>);

impl WebKey {
    /// Creates a new one.
    ///
    /// # Errors
    ///
    /// Fails if the library does.
    pub fn generate() -> Result<Self, Failure> {
        let new = || EcKey::generate(&*EcGroup::from_curve_name(Nid::X9_62_PRIME256V1)?);
        new().or_fail(ErrorCode::Unavailable, WHAT).map(Self)
    }

    /// Reads one in PEM form.
    ///
    /// # Errors
    ///
    /// `Invalid` if it is none.
    pub fn from_pem(pem: &[u8]) -> Result<Self, Failure> {
        let key = PKey::private_key_from_pem_callback(pem, |_| Ok(0)).and_then(|key| key.ec_key());
        let key = key.or_fail(ErrorCode::Invalid, WHAT)?;
        if key.group().curve_name() != Some(Nid::X9_62_PRIME256V1) {
            return Err(Failure::new(ErrorCode::Invalid, WHAT));
        }
        Ok(Self(key))
    }

    /// Its secret part in PEM form.
    ///
    /// # Errors
    ///
    /// Fails if the library does.
    pub fn to_pem(&self) -> Result<Vec<u8>, Failure> {
        let pem = PKey::from_ec_key(self.0.clone()).and_then(|key| key.private_key_to_pem_pkcs8());
        pem.or_fail(ErrorCode::Unavailable, WHAT)
    }

    /// Its public part as JSON, exactly in the form whose checksum names it.
    ///
    /// # Errors
    ///
    /// Fails if the library does.
    pub fn public(&self) -> Result<String, Failure> {
        let numbers = || {
            let (mut x, mut y) = (BigNum::new()?, BigNum::new()?);
            let mut context = BigNumContext::new()?;
            let point = self.0.public_key();
            point.affine_coordinates(self.0.group(), &mut x, &mut y, &mut context)?;
            Ok::<_, openssl::error::ErrorStack>((x.to_vec_padded(SIZE)?, y.to_vec_padded(SIZE)?))
        };
        let (x, y) = numbers().or_fail(ErrorCode::Unavailable, WHAT)?;
        let (x, y) = (web_text(&x), web_text(&y));
        Ok(format!(
            r#"{{"crv":"P-256","kty":"EC","x":"{x}","y":"{y}"}}"#
        ))
    }

    /// Signs as the method `ES256` wants it.
    ///
    /// # Errors
    ///
    /// Fails if the library does.
    pub fn sign(&self, content: &[u8]) -> Result<Vec<u8>, Failure> {
        let sign = || {
            let signature = EcdsaSig::sign(&sha256(content), &self.0)?;
            let mut bytes = signature.r().to_vec_padded(SIZE)?;
            bytes.extend(signature.s().to_vec_padded(SIZE)?);
            Ok::<_, openssl::error::ErrorStack>(bytes)
        };
        sign().or_fail(ErrorCode::Unavailable, WHAT)
    }
}

/// Creates a key for a website, and a request for a certificate that proves its
/// possession. Returns the key in PEM form and the request in DER form.
///
/// # Errors
///
/// Fails if the library does.
pub fn request(name: &str) -> Result<(String, Vec<u8>), Failure> {
    let what = "cannot create the key of a website";
    let key = WebKey::generate()?;
    let pem = String::from_utf8(key.to_pem()?).or_fail(ErrorCode::Unavailable, what)?;
    let build = || {
        let key = PKey::from_ec_key(key.0.clone())?;
        let mut request = X509ReqBuilder::new()?;
        request.set_version(0)?;
        // The name only counts in the extension.
        request.set_subject_name(&X509NameBuilder::new()?.build())?;
        request.set_pubkey(&key)?;
        let names = SubjectAlternativeName::new()
            .dns(name)
            .build(&request.x509v3_context(None))?;
        let mut extensions = Stack::new()?;
        extensions.push(names)?;
        request.add_extensions(&extensions)?;
        request.sign(&key, MessageDigest::sha256())?;
        request.build().to_der()
    };
    let request = build().or_fail(ErrorCode::Unavailable, what)?;
    Ok((pem, request))
}

#[cfg(test)]
mod tests {
    use super::*;
    use openssl::x509::X509Req;

    #[test]
    fn a_key_survives_and_its_signature_counts() {
        let key = WebKey::generate().unwrap();
        let same = WebKey::from_pem(&key.to_pem().unwrap()).unwrap();
        assert_eq!(same.public().unwrap(), key.public().unwrap());
        let signature = key.sign(b"text").unwrap();
        assert_eq!(signature.len(), 64);
        let number = |bytes: &[u8]| BigNum::from_slice(bytes).unwrap();
        let parts = EcdsaSig::from_private_components(
            number(&signature[..32]),
            number(&signature[32..]),
        );
        assert!(parts.unwrap().verify(&sha256(b"text"), &same.0).unwrap());
        assert!(WebKey::from_pem(b"nothing").is_err());
    }

    #[test]
    fn a_request_names_the_website() {
        let (key, request) = request("www.example.org").unwrap();
        assert!(key.contains("PRIVATE KEY"));
        let request = X509Req::from_der(&request).unwrap();
        assert!(request.verify(&request.public_key().unwrap()).unwrap());
        let text = String::from_utf8(request.to_text().unwrap()).unwrap();
        assert!(text.contains("DNS:www.example.org"), "{text}");
    }
}
