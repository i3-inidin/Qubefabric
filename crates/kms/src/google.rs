//! The adapter for Google Cloud KMS. A service account signs in with a statement that
//! it signs itself.

use openssl::base64::{decode_block, encode_block};
use openssl::hash::MessageDigest;
use openssl::pkey::PKey;
use openssl::sign::Signer;
use qf_crypto::bytes::web_text;
use qf_types::{ErrorCode, Failure, OrFail, now};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::Work;
use crate::config::{Kms, split};
use crate::web::{Client, Response, form, refusal, text, unexpected};

/// The right that is asked for.
const SCOPE: &str = "https://www.googleapis.com/auth/cloudkms";
/// Longer than one piece of work takes, in seconds.
const VALID: u64 = 5 * 60;

/// The file that Google hands out for a service account. It contains more than that.
#[derive(Deserialize)]
struct Account {
    client_email: String,
    private_key: String,
    token_uri: String,
}

/// Signs in and does one piece of work. The access ends by itself.
pub fn run(kms: &Kms, secret: &str, work: &Work) -> Result<Vec<u8>, Failure> {
    let what = "this is not the file of a service account";
    let account: Account = serde_json::from_str(secret).or_fail(ErrorCode::Invalid, what)?;
    let (.., path) = split(&account.token_uri)?;
    let sign_in = Client::new(&account.token_uri, &kms.authority, None)?;
    let statement = account.statement(now()).or_fail(ErrorCode::Invalid, what)?;
    let body = form(&[
        ("grant_type", "urn:ietf:params:oauth:grant-type:jwt-bearer"),
        ("assertion", &statement),
    ]);
    let token = crate::web::sign_in(&sign_in, path, &body)?;
    let client = Client::new(&kms.address, &kms.authority, None)?;
    let token = format!("Bearer {token}");
    let ask = |action: &str, body: &Value, what: &str| {
        let headers = [
            ("content-type", "application/json"),
            ("authorization", token.as_str()),
        ];
        let path = format!("/v1/{}:{action}", kms.key);
        let Response { status, body } =
            client.post(&path, &headers, body.to_string().as_bytes())?;
        if status == 200 {
            return Ok(body);
        }
        let reason = text(&body, "/error/message").unwrap_or_default();
        Err(refusal(status, what, reason))
    };
    match work {
        Work::Wrap { key, purpose } => {
            let body = json!({
                "plaintext": encode_block(key),
                "additionalAuthenticatedData": encode_block(purpose.as_bytes())
            });
            let answer = ask("encrypt", &body, "wrapping a key")?;
            Ok(text(&answer, "/ciphertext")?.as_bytes().to_vec())
        }
        Work::Open { wrapped, purpose } => {
            let body = json!({
                "ciphertext": wrapped,
                "additionalAuthenticatedData": encode_block(purpose.as_bytes())
            });
            let answer = ask("decrypt", &body, "opening a key")?;
            decode_block(text(&answer, "/plaintext")?).map_err(|_| unexpected())
        }
    }
}

impl Account {
    /// Says who is asking for what, signed (a JSON Web Token).
    fn statement(&self, now: u64) -> Result<String, openssl::error::ErrorStack> {
        let head = json!({ "alg": "RS256", "typ": "JWT" });
        let content = json!({
            "iss": self.client_email,
            "scope": SCOPE,
            "aud": self.token_uri,
            "iat": now,
            "exp": now + VALID
        });
        let part = |value: Value| web_text(value.to_string().as_bytes());
        let text = format!("{}.{}", part(head), part(content));
        let key = PKey::private_key_from_pem(self.private_key.as_bytes())?;
        let mut signer = Signer::new(MessageDigest::sha256(), &key)?;
        let signature = signer.sign_oneshot_to_vec(text.as_bytes())?;
        Ok(format!("{text}.{}", web_text(&signature)))
    }
}

#[cfg(test)]
mod tests {
    use openssl::rsa::Rsa;
    use openssl::sign::Verifier;

    use super::*;
    use crate::web::read_web_text;

    #[test]
    fn the_statement_can_be_checked_with_the_public_key() {
        let key = PKey::from_rsa(Rsa::generate(2048).unwrap()).unwrap();
        let pem = key.private_key_to_pem_pkcs8().unwrap();
        let account = Account {
            client_email: "one@example.iam.gserviceaccount.com".to_owned(),
            private_key: String::from_utf8(pem).unwrap(),
            token_uri: "https://oauth2.googleapis.com/token".to_owned(),
        };
        let statement = account.statement(1000).unwrap();
        let (text, signature) = statement.rsplit_once('.').unwrap();
        let signature = read_web_text(signature).unwrap();
        let mut verifier = Verifier::new(MessageDigest::sha256(), &key).unwrap();
        assert!(
            verifier
                .verify_oneshot(&signature, text.as_bytes())
                .unwrap()
        );
        let content = read_web_text(text.split_once('.').unwrap().1).unwrap();
        let content: Value = serde_json::from_slice(&content).unwrap();
        assert_eq!(content["aud"], "https://oauth2.googleapis.com/token");
        assert_eq!(content["exp"], 1300);
    }
}
