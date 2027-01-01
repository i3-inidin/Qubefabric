//! The adapter for AWS KMS. Each request is signed with an access key (signature
//! version 4), so there is no sign-in and nothing to sign out from.

use openssl::base64::{decode_block, encode_block};
use openssl::error::ErrorStack;
use openssl::hash::MessageDigest;
use openssl::pkey::PKey;
use openssl::sign::Signer;
use qf_types::{ErrorCode, Failure, OrFail, date, now};
use serde_json::{Value, json};

use crate::Work;
use crate::config::Kms;
use crate::web::{Client, Response, refusal, text, unexpected};

const KIND: &str = "application/x-amz-json-1.1";

/// Does one piece of work.
pub fn run(kms: &Kms, secret: &str, work: &Work) -> Result<Vec<u8>, Failure> {
    // What a key is for has to be the same when it is opened.
    let context = |purpose: &str| json!({ "qubefabric": purpose });
    match work {
        Work::Wrap { key, purpose } => {
            let body = json!({
                "KeyId": kms.key,
                "Plaintext": encode_block(key),
                "EncryptionContext": context(purpose)
            });
            let answer = ask(kms, secret, "Encrypt", &body)?;
            Ok(text(&answer, "/CiphertextBlob")?.as_bytes().to_vec())
        }
        Work::Open { wrapped, purpose } => {
            let body = json!({
                "KeyId": kms.key,
                "CiphertextBlob": wrapped,
                "EncryptionContext": context(purpose)
            });
            let answer = ask(kms, secret, "Decrypt", &body)?;
            decode_block(text(&answer, "/Plaintext")?).map_err(|_| unexpected())
        }
    }
}

fn ask(kms: &Kms, secret: &str, what: &str, body: &Value) -> Result<Value, Failure> {
    let client = Client::new(&kms.address, &kms.authority, None)?;
    let body = body.to_string();
    let target = format!("TrentService.{what}");
    let time = moment(now());
    let headers = [
        ("content-type", KIND),
        ("host", client.host()),
        ("x-amz-date", &time),
        ("x-amz-target", &target),
    ];
    let signature = Signature {
        region: &kms.realm,
        service: "kms",
        account: &kms.account,
        secret,
        time: &time,
    };
    let signature = signature.header(&headers, body.as_bytes());
    let signature = signature.or_fail(ErrorCode::Unavailable, "cannot sign for the KMS")?;
    let sent = [
        headers[0],
        headers[2],
        headers[3],
        ("authorization", &signature),
    ];
    let Response { status, body } = client.post("/", &sent, body.as_bytes())?;
    if status == 200 {
        return Ok(body);
    }
    // For example `AccessDeniedException`, and sometimes a sentence.
    let kind = body["__type"].as_str().unwrap_or_default();
    let kind = kind.rsplit('#').next().unwrap_or_default();
    let words = body["message"].as_str().or(body["Message"].as_str());
    let reason = format!("{kind} {}", words.unwrap_or_default());
    // AWS also answers with 400 if only its own parts do not reach each other.
    let status = match kind {
        "ThrottlingException" | "DependencyTimeoutException" | "KMSInternalException" => 500,
        _ => status,
    };
    Err(refusal(status, what, reason.trim()))
}

/// The time as AWS writes it, for example `20150830T123600Z`.
fn moment(seconds: u64) -> String {
    let time = date(seconds).replace(['-', ':'], "").replace(' ', "T");
    format!("{time}Z")
}

/// Everything that a signature depends on, apart from the request.
struct Signature<'a> {
    region: &'a str,
    service: &'a str,
    account: &'a str,
    secret: &'a str,
    time: &'a str,
}

impl Signature<'_> {
    /// The header for a request to `/`. The names of `headers` have to be in
    /// alphabetical order and small letters.
    fn header(&self, headers: &[(&str, &str)], body: &[u8]) -> Result<String, ErrorStack> {
        let names: Vec<&str> = headers.iter().map(|(name, _)| *name).collect();
        let names = names.join(";");
        let lines = headers
            .iter()
            .map(|(name, value)| format!("{name}:{value}\n"));
        let request = format!(
            "POST\n/\n\n{}\n{names}\n{}",
            lines.collect::<String>(),
            hex(&qf_crypto::digest_bytes(body))
        );
        let (day, region, service) = (&self.time[..8], self.region, self.service);
        let scope = format!("{day}/{region}/{service}/aws4_request");
        let text = format!(
            "AWS4-HMAC-SHA256\n{}\n{scope}\n{}",
            self.time,
            hex(&qf_crypto::digest_bytes(request.as_bytes()))
        );
        let mut key = format!("AWS4{}", self.secret).into_bytes();
        for part in [day, region, service, "aws4_request"] {
            key = mark(&key, part)?;
        }
        Ok(format!(
            "AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={names}, Signature={}",
            self.account,
            hex(&mark(&key, &text)?)
        ))
    }
}

/// HMAC with SHA-256.
fn mark(key: &[u8], text: &str) -> Result<Vec<u8>, ErrorStack> {
    let key = PKey::hmac(key)?;
    Signer::new(MessageDigest::sha256(), &key)?.sign_oneshot_to_vec(text.as_bytes())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_signature_is_that_of_the_published_example() {
        // `post-vanilla` of the test suite for signature version 4.
        let time = moment(1_440_938_160);
        assert_eq!(time, "20150830T123600Z");
        let signature = Signature {
            region: "us-east-1",
            service: "service",
            account: "AKIDEXAMPLE",
            secret: "wJalrXUtnFEMI/K7MDENG+bPxRfiCYEXAMPLEKEY",
            time: &time,
        };
        let headers = [("host", "example.amazonaws.com"), ("x-amz-date", &time)];
        let header = signature.header(&headers, b"").unwrap();
        assert_eq!(
            header,
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20150830/us-east-1/service/aws4_request, \
             SignedHeaders=host;x-amz-date, \
             Signature=5da7c1a2acd57cee7505fc6676e4e544621c30862966e37dddb68e92efbe5d6b"
        );
    }
}
