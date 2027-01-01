//! The adapter for Azure Key Vault. An application signs in with its secret, and an
//! RSA key of the vault does the work.
//!
//! Such a key cannot be told what the wrapped data is for. Therefore a mark of the
//! purpose is wrapped together with it and compared when it is opened.

use openssl::memcmp;
use qf_crypto::bytes::web_text;
use qf_types::{ErrorCode, Failure};
use serde_json::{Value, json};

use crate::Work;
use crate::config::Kms;
use crate::web::{Client, Response, form, read_web_text, refusal, text, unexpected};

const VERSION: &str = "api-version=7.4";
const METHOD: &str = "RSA-OAEP-256";

/// Signs in and does one piece of work. The access ends by itself after an hour.
pub fn run(kms: &Kms, secret: &str, work: &Work) -> Result<Vec<u8>, Failure> {
    let token = sign_in(kms, secret)?;
    let vault = Vault {
        client: Client::new(&kms.address, &kms.authority, None)?,
        token: format!("Bearer {token}"),
    };
    match work {
        Work::Wrap { key, purpose } => {
            let mut data = qf_crypto::digest_bytes(purpose.as_bytes()).to_vec();
            data.extend_from_slice(key);
            let path = format!("/keys/{}/wrapkey", kms.key);
            let answer = vault.ask(&path, &web_text(&data), "wrapping a key")?;
            // Only this version of the key can open it.
            let version = text(&answer, "/kid")?
                .rsplit('/')
                .next()
                .unwrap_or_default();
            if version.is_empty() || !version.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
                return Err(unexpected());
            }
            Ok(format!("{version}:{}", text(&answer, "/value")?).into_bytes())
        }
        Work::Open { wrapped, purpose } => {
            let damaged = || Failure::new(ErrorCode::Invalid, "the wrapped key is damaged");
            let (version, value) = wrapped.split_once(':').ok_or_else(damaged)?;
            let path = format!("/keys/{}/{version}/unwrapkey", kms.key);
            let answer = vault.ask(&path, value, "opening a key")?;
            let data = read_web_text(text(&answer, "/value")?).ok_or_else(unexpected)?;
            let mark = qf_crypto::digest_bytes(purpose.as_bytes());
            match data.split_first_chunk::<32>() {
                Some((found, key)) if memcmp::eq(found, &mark) => Ok(key.to_vec()),
                _ => {
                    let text = "this key was wrapped for something else";
                    Err(Failure::new(ErrorCode::Denied, text))
                }
            }
        }
    }
}

fn sign_in(kms: &Kms, secret: &str) -> Result<String, Failure> {
    let address = kms.sign_in()?;
    let client = Client::new(&address, &kms.authority, None)?;
    // The vault `one.vault.azure.net` belongs to `vault.azure.net`.
    let (host, ..) = crate::config::split(&kms.address)?;
    let service = host.split_once('.').map_or(host, |(_, service)| service);
    let body = form(&[
        ("grant_type", "client_credentials"),
        ("client_id", &kms.account),
        ("client_secret", secret),
        ("scope", &format!("https://{service}/.default")),
    ]);
    let (.., path) = crate::config::split(&address)?;
    let path = format!("{path}/oauth2/v2.0/token");
    crate::web::sign_in(&client, &path, &body)
}

struct Vault<'a> {
    client: Client<'a>,
    token: String,
}

impl Vault<'_> {
    fn ask(&self, path: &str, value: &str, what: &str) -> Result<Value, Failure> {
        let headers = [
            ("content-type", "application/json"),
            ("authorization", self.token.as_str()),
        ];
        let body = json!({ "alg": METHOD, "value": value }).to_string();
        let path = format!("{path}?{VERSION}");
        let Response { status, body } = self.client.post(&path, &headers, body.as_bytes())?;
        if status == 200 {
            return Ok(body);
        }
        let reason = text(&body, "/error/message").unwrap_or_default();
        Err(refusal(status, what, reason))
    }
}
