//! The steps from an account to a certificate.

use std::path::Path;
use std::thread::sleep;
use std::time::{Duration, Instant};

use qf_crypto::WebKey;
use qf_crypto::bytes::web_text;
use qf_types::{ErrorCode, Failure};
use serde_json::{Value, json};

use crate::Order;
use crate::signed::{Line, reason};

const PAUSE: Duration = Duration::from_secs(3);
/// The authority looks from several places, which takes a while.
const PATIENCE: Duration = Duration::from_secs(180);

/// One authority at which this server has an account.
pub struct Authority<'a> {
    line: Line<'a>,
    contents: Value,
}

/// What the authority wants to see.
pub struct Challenge {
    /// Last part of the address where it looks.
    pub token: String,
    /// What it wants to find there.
    pub answer: String,
    /// Where it is told that it can look.
    address: String,
    /// Where it says what it has found.
    outcome: String,
}

impl<'a> Authority<'a> {
    /// Finds the account of this server, or creates one. Whoever gave the order
    /// has accepted the terms.
    pub fn enter(order: &Order, folder: &'a Path) -> Result<Self, Failure> {
        let key = WebKey::from_pem(order.account.as_bytes())?;
        let mut line = Line::new(folder, order.trusted.as_deref(), key)?;
        let contents = line.get(&order.directory)?;
        line.numbers = text(&contents, "newNonce")?;
        let wanted = json!({ "termsOfServiceAgreed": true });
        let answer = line.post(&text(&contents, "newAccount")?, Some(&wanted))?;
        line.account = Some(answer.place.ok_or_else(unexpected)?);
        Ok(Self { line, contents })
    }

    /// Orders a certificate and returns the address of the order.
    pub fn order(&mut self, name: &str) -> Result<String, Failure> {
        let wanted = json!({ "identifiers": [{ "type": "dns", "value": name }] });
        let address = text(&self.contents, "newOrder")?;
        let answer = self.line.post(&address, Some(&wanted))?;
        answer.place.ok_or_else(unexpected)
    }

    /// What has to be proven for an order. Nothing, if that was done lately.
    pub fn challenges(&mut self, order: &str) -> Result<Vec<Challenge>, Failure> {
        let order = self.line.post(order, None)?.data()?;
        let mut challenges = Vec::new();
        for outcome in order["authorizations"].as_array().into_iter().flatten() {
            let outcome = outcome.as_str().ok_or_else(unexpected)?;
            let found = self.line.post(outcome, None)?.data()?;
            if found["status"] == "valid" {
                continue;
            }
            let mut offered = found["challenges"].as_array().into_iter().flatten();
            let chosen = offered
                .find(|one| one["type"] == "http-01")
                .ok_or_else(|| {
                    let text = "the authority does not accept a proof through port 80";
                    Failure::new(ErrorCode::Unavailable, text)
                })?;
            let token = text(chosen, "token")?;
            challenges.push(Challenge {
                answer: self.line.proof(&token)?,
                address: text(chosen, "url")?,
                outcome: outcome.to_owned(),
                token,
            });
        }
        Ok(challenges)
    }

    /// Lets the authority look, and waits for what it says.
    pub fn prove(&mut self, challenge: &Challenge) -> Result<(), Failure> {
        self.line.post(&challenge.address, Some(&json!({})))?;
        let found = self.wait(&challenge.outcome, &["pending", "processing"])?;
        if found["status"] == "valid" {
            return Ok(());
        }
        let mut tried = found["challenges"].as_array().into_iter().flatten();
        let reason = tried.find_map(|one| reason(&one["error"]));
        let reason = reason.unwrap_or_else(|| "it gave no reason".to_owned());
        let text = format!("the authority could not see the website: {reason}");
        Err(Failure::new(ErrorCode::Denied, text))
    }

    /// Hands the request in and returns the certificate, in PEM form together
    /// with those that vouch for it.
    pub fn finish(&mut self, order: &str, request: &[u8]) -> Result<String, Failure> {
        let ready = self.wait(order, &["pending"])?;
        if ready["status"] == "ready" {
            let content = json!({ "csr": web_text(request) });
            let address = text(&ready, "finalize")?;
            self.line.post(&address, Some(&content))?;
        }
        let done = self.wait(order, &["ready", "processing"])?;
        if done["status"] != "valid" {
            let reason = reason(&done["error"]).unwrap_or_else(|| "no reason was given".to_owned());
            let text = format!("the authority issues no certificate: {reason}");
            return Err(Failure::new(ErrorCode::Denied, text));
        }
        let certificate = self.line.post(&text(&done, "certificate")?, None)?;
        String::from_utf8(certificate.content).map_err(|_| unexpected())
    }

    /// Asks until the state is none of these.
    fn wait(&mut self, address: &str, states: &[&str]) -> Result<Value, Failure> {
        let begun = Instant::now();
        loop {
            let found = self.line.post(address, None)?.data()?;
            let state = found["status"].as_str().unwrap_or_default();
            if !states.contains(&state) {
                return Ok(found);
            }
            if begun.elapsed() > PATIENCE {
                let text = "the authority does not come to an end, please try again later";
                return Err(Failure::new(ErrorCode::Unavailable, text));
            }
            sleep(PAUSE);
        }
    }
}

fn text(value: &Value, field: &str) -> Result<String, Failure> {
    let text = value[field].as_str().map(str::to_owned);
    text.ok_or_else(unexpected)
}

fn unexpected() -> Failure {
    let text = "the authority gave an unexpected answer";
    Failure::new(ErrorCode::Invalid, text)
}
