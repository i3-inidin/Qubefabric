//! The adapter for OpenBao: signs in with a certificate and lets the engine
//! `transit` do the work.

use openssl::base64::{decode_block, encode_block};
use qf_types::{ErrorCode, Failure};
use serde_json::{Value, json};

use crate::Work;
use crate::config::Kms;
use crate::credential::Credential;
use crate::web::{Client, Response};

/// Signs in, does one piece of work and signs out again. No access is left over
/// that somebody could use later.
pub fn run(kms: &Kms, credential: &Credential, work: &Work) -> Result<Vec<u8>, Failure> {
    let client = Client::new(kms, credential)?;
    let login = client.post("/v1/auth/cert/login", "", &json!({}))?;
    let login = accepted(login, "sign-in")?;
    let token = text(&login, "/auth/client_token")?;
    // A line break would end the line of the request it is put into.
    if !token.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err(unexpected());
    }
    let result = carry_out(&client, token, &kms.key, work);
    // It would end by itself. If this fails, nothing is lost.
    let _ = client.post("/v1/auth/token/revoke-self", token, &json!({}));
    result
}

fn carry_out(client: &Client<'_>, token: &str, key: &str, work: &Work) -> Result<Vec<u8>, Failure> {
    let encode = |bytes: &[u8]| encode_block(bytes);
    match work {
        Work::Wrap {
            key: secret,
            purpose,
        } => {
            let body = json!({
                "plaintext": encode(secret),
                "associated_data": encode(purpose.as_bytes())
            });
            let path = format!("/v1/transit/encrypt/{key}");
            let answer = accepted(client.post(&path, token, &body)?, "wrapping a key")?;
            Ok(text(&answer, "/data/ciphertext")?.as_bytes().to_vec())
        }
        Work::Open { wrapped, purpose } => {
            let body = json!({
                "ciphertext": wrapped,
                "associated_data": encode(purpose.as_bytes())
            });
            let path = format!("/v1/transit/decrypt/{key}");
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
    let reason = errors.join(", ");
    let (code, text) = match status {
        503 => (ErrorCode::Unavailable, "the KMS is sealed or not ready"),
        500.. | 429 => (ErrorCode::Unavailable, "the KMS has a fault"),
        _ => (ErrorCode::Denied, "the KMS refuses this server"),
    };
    let text = format!("{text}, {what}: {reason} (status {status})");
    Err(Failure::new(code, text))
}

fn text<'a>(answer: &'a Value, place: &str) -> Result<&'a str, Failure> {
    let found = answer.pointer(place).and_then(Value::as_str);
    found.ok_or_else(unexpected)
}

fn unexpected() -> Failure {
    Failure::new(ErrorCode::Unavailable, "unexpected answer of the KMS")
}

#[cfg(test)]
mod tests {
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
