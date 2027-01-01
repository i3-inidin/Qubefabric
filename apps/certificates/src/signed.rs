//! Signed requests, as RFC 8555 wants them.

use std::fs;
use std::path::{Path, PathBuf};

use qf_crypto::WebKey;
use qf_crypto::bytes::web_text;
use qf_curl::{Proof, Request, USUAL_PATIENCE, header, send};
use qf_types::{ErrorCode, Failure, OrFail, printable};
use serde_json::{Value, json};

/// Largest answer.
const LIMIT: u64 = 1024 * 1024;
const WHAT: &str = "answer of the authority";

/// The way to one authority.
pub struct Line<'a> {
    folder: &'a Path,
    trusted: Option<PathBuf>,
    key: WebKey,
    /// Address of the account, once it is known.
    pub account: Option<String>,
    /// Where to get a number that is valid once.
    pub numbers: String,
    /// The next one, if there is one already.
    number: Option<String>,
}

/// What came back.
pub struct Answer {
    pub content: Vec<u8>,
    /// Address of what was created.
    pub place: Option<String>,
}

impl Answer {
    pub fn data(&self) -> Result<Value, Failure> {
        serde_json::from_slice(&self.content).or_fail(ErrorCode::Invalid, WHAT)
    }
}

impl<'a> Line<'a> {
    pub fn new(folder: &'a Path, trusted: Option<&str>, key: WebKey) -> Result<Self, Failure> {
        let trusted = trusted
            .map(|pem| {
                let file = folder.join("authority.pem");
                let written = fs::write(&file, pem).or_fail(ErrorCode::Unavailable, WHAT);
                written.map(|()| file)
            })
            .transpose()?;
        Ok(Self {
            folder,
            trusted,
            key,
            account: None,
            numbers: String::new(),
            number: None,
        })
    }

    /// Asks without a signature.
    pub fn get(&self, address: &str) -> Result<Value, Failure> {
        let (status, answer) = self.exchange(address, "application/json", None)?;
        if status != 200 {
            return Err(refused(status, &answer));
        }
        answer.data()
    }

    /// Sends something with a signature. Without content it only asks.
    pub fn post(&mut self, address: &str, content: Option<&Value>) -> Result<Answer, Failure> {
        for _ in 0..4 {
            let number = match self.number.take() {
                Some(number) => number,
                None => self.fresh_number()?,
            };
            let body = self.sign(address, &number, content)?;
            let file = self.folder.join("request");
            fs::write(&file, body.to_string()).or_fail(ErrorCode::Unavailable, WHAT)?;
            let accept = "application/pem-certificate-chain, application/json";
            let (status, answer) = self.exchange(address, accept, Some(&file))?;
            self.number = header(&self.answer(), "replay-nonce");
            if (200..300).contains(&status) {
                return Ok(answer);
            }
            let kind = answer.data().unwrap_or_default();
            let kind = kind["type"].as_str().unwrap_or_default();
            // The number was too old. That happens, the next one is there.
            if kind.ends_with(":badNonce") {
                continue;
            }
            return Err(refused(status, &answer));
        }
        Err(Failure::new(ErrorCode::Unavailable, WHAT))
    }

    /// What has to be shown under the name of the website for this token.
    pub fn proof(&self, token: &str) -> Result<String, Failure> {
        let name = qf_crypto::digest_bytes(self.key.public()?.as_bytes());
        Ok(format!("{token}.{}", web_text(&name)))
    }

    fn fresh_number(&self) -> Result<String, Failure> {
        self.exchange(&self.numbers, "*/*", None)?;
        let number = header(&self.answer(), "replay-nonce");
        number.ok_or_else(|| Failure::new(ErrorCode::Invalid, WHAT))
    }

    fn sign(&self, address: &str, number: &str, content: Option<&Value>) -> Result<Value, Failure> {
        let mut head = json!({ "alg": "ES256", "nonce": number, "url": address });
        match &self.account {
            Some(account) => head["kid"] = account.as_str().into(),
            None => {
                let public = serde_json::from_str(&self.key.public()?);
                head["jwk"] = public.or_fail(ErrorCode::Invalid, "own key")?;
            }
        }
        let head = web_text(head.to_string().as_bytes());
        let content = content.map(ToString::to_string).unwrap_or_default();
        let content = web_text(content.as_bytes());
        let signature = self.key.sign(format!("{head}.{content}").as_bytes())?;
        Ok(json!({ "protected": head, "payload": content, "signature": web_text(&signature) }))
    }

    fn exchange(
        &self,
        address: &str,
        accept: &str,
        body: Option<&Path>,
    ) -> Result<(u16, Answer), Failure> {
        if !address.starts_with("https://") || address.contains(char::is_whitespace) {
            return Err(Failure::new(ErrorCode::Invalid, WHAT));
        }
        let to = self.answer();
        let request = Request {
            address,
            proof: Proof::None,
            accept,
            to: &to,
            limit: LIMIT,
            send: body.map(|file| (file, "application/jose+json")),
            authority: self.trusted.as_deref(),
            user: None,
            patience: USUAL_PATIENCE,
        };
        let status = send(&request, |_| {})?;
        let answer = Answer {
            // An empty answer leaves no file behind.
            content: fs::read(&to).unwrap_or_default(),
            place: header(&to, "location"),
        };
        Ok((status, answer))
    }

    fn answer(&self) -> PathBuf {
        self.folder.join("answer")
    }
}

/// The reason in the words of the authority. They help the person best.
fn refused(status: u16, answer: &Answer) -> Failure {
    let reason = reason(&answer.data().unwrap_or_default());
    let reason = reason.unwrap_or_else(|| format!("it answered with status {status}"));
    let text = format!("the authority refuses: {reason}");
    Failure::new(ErrorCode::Denied, text)
}

/// The explanation in a description of a problem.
pub fn reason(problem: &Value) -> Option<String> {
    let text: String = problem["detail"].as_str()?.chars().take(500).collect();
    Some(printable(&text).replace('\n', " "))
}
