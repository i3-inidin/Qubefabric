//! The adapter for the key management service of `OVHcloud` (OKMS). A service account signs
//! in with its secret, or the token of a local user is enough by itself.
//!
//! A symmetric key does the work. What the wrapped data is for becomes part of it, and
//! has to be the same when it is opened.

use openssl::base64::{decode_block, encode_block};
use qf_crypto::bytes::web_text;
use qf_types::Failure;
use serde_json::{Value, json};

use crate::Work;
use crate::config::Kms;
use crate::web::{Client, Response, form, refusal, text, unexpected};

/// Does one piece of work. An access of a service account ends by itself after an hour.
pub fn run(kms: &Kms, secret: &str, work: &Work) -> Result<Vec<u8>, Failure> {
    let token = match kms.service_account() {
        Some((host, account)) => sign_in(kms, host, account, secret)?,
        None => secret.to_owned(),
    };
    let domain = Domain {
        client: Client::new(&kms.address, &kms.authority, None)?,
        place: format!("/api/{}/v1/servicekey/{}", kms.realm, kms.key),
        token: format!("Bearer {token}"),
    };
    match work {
        Work::Wrap { key, purpose } => {
            let body = json!({ "plaintext": encode_block(key), "context": context(purpose) });
            let answer = domain.ask("encrypt", &body, "wrapping a key")?;
            Ok(text(&answer, "/ciphertext")?.as_bytes().to_vec())
        }
        Work::Open { wrapped, purpose } => {
            let body = json!({ "ciphertext": wrapped, "context": context(purpose) });
            let answer = domain.ask("decrypt", &body, "opening a key")?;
            decode_block(text(&answer, "/plaintext")?).map_err(|_| unexpected())
        }
    }
}

/// At most 64 characters are possible there, and a purpose may be longer.
fn context(purpose: &str) -> String {
    web_text(&qf_crypto::digest_bytes(purpose.as_bytes()))
}

fn sign_in(kms: &Kms, host: &str, account: &str, secret: &str) -> Result<String, Failure> {
    let address = format!("https://{host}");
    let client = Client::new(&address, &kms.authority, None)?;
    let body = form(&[
        ("grant_type", "client_credentials"),
        ("client_id", account),
        ("client_secret", secret),
        ("scope", "all"),
    ]);
    crate::web::sign_in(&client, "/auth/oauth2/token", &body)
}

struct Domain<'a> {
    client: Client<'a>,
    place: String,
    token: String,
}

impl Domain<'_> {
    fn ask(&self, order: &str, body: &Value, what: &str) -> Result<Value, Failure> {
        let headers = [
            ("content-type", "application/json"),
            ("authorization", self.token.as_str()),
        ];
        let path = format!("{}/{order}", self.place);
        let body = body.to_string();
        let Response { status, body } = self.client.post(&path, &headers, body.as_bytes())?;
        if status == 200 {
            return Ok(body);
        }
        let reasons = body["errors"].as_array().into_iter().flatten();
        let reasons: Vec<&str> = reasons.filter_map(Value::as_str).collect();
        Err(refusal(status, what, &reasons.join(", ")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_purpose_fits() {
        let long = "volume data of cube ".repeat(20);
        assert!(context(&long).len() <= 64);
        assert_ne!(context(&long), context("volume data of cube "));
    }
}
