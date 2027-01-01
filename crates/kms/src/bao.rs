//! The adapter for `OpenBao`: signs in with a certificate and lets the engine
//! `transit` do the work.
//!
//! The name of the key may begin with the path of the engine, if that is another one.

use openssl::base64::{decode_block, encode_block};
use qf_types::Failure;
use serde_json::{Value, json};

use crate::Work;
use crate::config::Kms;
use crate::credential::Credential;
use crate::web::{Client, Response, refusal, text, unexpected};

/// Signs in, does one piece of work and signs out again. No access is left over
/// that somebody could use later.
pub fn run(kms: &Kms, credential: &Credential, work: &Work) -> Result<Vec<u8>, Failure> {
    let client = Client::new(&kms.address, &kms.authority, Some(credential))?;
    let bao = Bao {
        client: &client,
        namespace: &kms.realm,
    };
    let place = if kms.account.is_empty() {
        "cert"
    } else {
        &kms.account
    };
    let login = bao.post(&format!("/v1/auth/{place}/login"), "", &json!({}))?;
    let login = accepted(login, "sign-in")?;
    let token = text(&login, "/auth/client_token")?;
    let result = carry_out(&bao, token, &kms.key, work);
    // It would end by itself. If this fails, nothing is lost.
    let _ = bao.post("/v1/auth/token/revoke-self", token, &json!({}));
    result
}

struct Bao<'a> {
    client: &'a Client<'a>,
    namespace: &'a str,
}

impl Bao<'_> {
    fn post(&self, path: &str, token: &str, body: &Value) -> Result<Response, Failure> {
        let mut headers = vec![("content-type", "application/json")];
        for (name, value) in [
            ("x-vault-token", token),
            ("x-vault-namespace", self.namespace),
        ] {
            if !value.is_empty() {
                headers.push((name, value));
            }
        }
        self.client
            .post(path, &headers, body.to_string().as_bytes())
    }
}

fn carry_out(client: &Bao<'_>, token: &str, key: &str, work: &Work) -> Result<Vec<u8>, Failure> {
    let encode = |bytes: &[u8]| encode_block(bytes);
    let (engine, key) = key.rsplit_once('/').unwrap_or(("transit", key));
    match work {
        Work::Wrap {
            key: secret,
            purpose,
        } => {
            let body = json!({
                "plaintext": encode(secret),
                "associated_data": encode(purpose.as_bytes())
            });
            let path = format!("/v1/{engine}/encrypt/{key}");
            let answer = accepted(client.post(&path, token, &body)?, "wrapping a key")?;
            Ok(text(&answer, "/data/ciphertext")?.as_bytes().to_vec())
        }
        Work::Open { wrapped, purpose } => {
            let body = json!({
                "ciphertext": wrapped,
                "associated_data": encode(purpose.as_bytes())
            });
            let path = format!("/v1/{engine}/decrypt/{key}");
            let answer = accepted(client.post(&path, token, &body)?, "opening a key")?;
            decode_block(text(&answer, "/data/plaintext")?).map_err(|_| unexpected())
        }
    }
}

/// Turns a refusal into a reason for people.
fn accepted(response: Response, what: &str) -> Result<Value, Failure> {
    let Response { status, body } = response;
    if (200..300).contains(&status) {
        return Ok(body);
    }
    let errors = body["errors"].as_array().into_iter().flatten();
    let errors: Vec<&str> = errors.filter_map(Value::as_str).map(str::trim).collect();
    Err(refusal(status, what, &errors.join(", ")))
}

#[cfg(test)]
mod tests {
    use qf_types::ErrorCode;

    use super::*;

    #[test]
    fn a_refusal_is_told_apart_from_a_fault() {
        let answer = |status| Response {
            status,
            body: json!({ "errors": ["permission denied"] }),
        };
        let code = |status| accepted(answer(status), "sign-in").unwrap_err().code();
        assert_eq!(code(403), ErrorCode::Denied);
        assert_eq!(code(400), ErrorCode::Denied);
        assert_eq!(code(503), ErrorCode::Unavailable);
        assert!(accepted(answer(204), "sign-in").is_ok());
    }
}
