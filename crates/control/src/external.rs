//! People for whom an identity service vouches.
//!
//! The browser gets a code from the service. Only the helper can exchange it for the
//! answer, because it knows the secret of this server there.

use qf_access::Action;
use qf_audit::Journal;
use qf_crypto::{BrowserKey, Purpose};
use qf_login::{Account, Factor, SessionKey, nonce};
use qf_protocol::{ExternalOrder, Reply, Voucher, passkey_content};
use qf_types::{ErrorCode, Failure, Id, OrFail};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::control::{Caller, Control};
use crate::orders::{Checked, Executor, Outcome, name};
use crate::settings::known;

const SERVICE: &str = "identity service";

/// Who has signed in there, as the helper says.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Found {
    account: String,
    subject: String,
}

impl<E: Executor, J: Journal> Control<E, J> {
    /// What a browser needs to send somebody there, or null.
    pub(crate) fn external(&self) -> Result<Reply, Failure> {
        let service = self.accounts.service()?;
        let data = service.map_or(Value::Null, |service| {
            json!({
                "issuer": service.issuer,
                "authorize": service.authorize,
                "client": service.client,
                "scopes": service.scopes,
            })
        });
        Ok(Reply::Data { data })
    }

    /// The same for somebody who can confirm orders in this way.
    pub(crate) fn voucher(&self, account: &Account) -> Result<Value, Failure> {
        if account.external.is_none() {
            return Ok(Value::Null);
        }
        match self.external()? {
            Reply::Data { data } => Ok(data),
            _ => Ok(Value::Null),
        }
    }

    /// Opens a session with the answer of the service.
    pub(crate) fn sign_in_external(
        &self,
        challenge: &str,
        key: &[u8],
        voucher: &Voucher,
    ) -> Result<Reply, Failure> {
        let refused = |text: &str| {
            self.count_refusal();
            Err(Failure::new(ErrorCode::Denied, text))
        };
        if !self.takes(challenge) {
            return refused("this attempt took too long, please try again");
        }
        let nonce = nonce(Purpose::SignIn, &passkey_content(challenge, key));
        let input = json!({ "voucher": voucher, "nonce": nonce }).to_string();
        let answer = self.executor.run(&["external-sign-in"], input.as_bytes())?;
        if answer.code != 0 {
            // Only somebody whom the service knows gets this far, and it says nothing
            // about others.
            return refused(&answer.text);
        }
        let found: Found =
            serde_json::from_str(&answer.text).or_fail(ErrorCode::UnknownOutcome, SERVICE)?;
        let account = Id::parse(&found.account).or_fail(ErrorCode::UnknownOutcome, SERVICE)?;
        let account = self.accounts.find(&account)?;
        let factor = Factor::External(found.subject);
        let Some(service) = self.accounts.service()?.filter(|_| account.has(&factor)) else {
            return refused("sign-in refused");
        };
        let key = SessionKey::Browser(BrowserKey::from_der(key)?);
        let minutes = service.minutes;
        let session = self
            .state()
            .sessions
            .open(&account, factor, key, minutes)?;
        let detail = format!("vouched for by {}", service.issuer);
        self.welcome(&account, session, &detail, minutes)
    }

    /// Whether the service says that the person has just confirmed exactly this.
    pub(crate) fn is_vouched(
        &self,
        caller: &Caller<'_>,
        content: &[u8],
        voucher: &Voucher,
    ) -> Result<bool, Failure> {
        let Some(external) = &caller.account.external else {
            return Ok(false);
        };
        let input = json!({
            "voucher": voucher,
            "nonce": nonce(Purpose::Confirmation, content),
            "subject": external.subject,
        });
        let input = input.to_string();
        let Outcome { code, text } = self
            .executor
            .run(&["external-confirm"], input.as_bytes())?;
        if code == 0 {
            return Ok(true);
        }
        Err(Failure::new(ErrorCode::MissingProof, text))
    }
}

impl<'a> Checked<'a> {
    /// Reads one.
    pub(crate) fn of_external(order: &'a ExternalOrder) -> Result<Self, Failure> {
        let input = |order: &mut Self, fields: &Value| {
            order.input = fields.to_string().into_bytes().into();
        };
        match order {
            ExternalOrder::SetExternal {
                issuer,
                client,
                secret,
                scopes,
                claim,
                minutes,
                dated,
                authority,
            } => {
                let words = vec!["external-set"];
                let mut order = Self::plain(Action::SetExternal, SERVICE, words);
                let fields = json!({
                    "issuer": issuer,
                    "client": client,
                    "secret": secret,
                    "scopes": scopes,
                    "claim": claim,
                    "minutes": minutes,
                    "dated": dated,
                    "authority": authority,
                });
                input(&mut order, &fields);
                Ok(order)
            }
            ExternalOrder::EndExternal {} => {
                let words = vec!["external-off"];
                Ok(Self::plain(Action::EndExternal, SERVICE, words))
            }
            ExternalOrder::SetGroup { group, roles } => {
                known(roles)?;
                let words = vec!["external-group"];
                let mut order = Self::plain(Action::SetExternal, SERVICE, words);
                input(&mut order, &json!({ "name": group, "roles": roles }));
                Ok(order)
            }
            ExternalOrder::RemoveGroup { group } => {
                let words = vec!["external-group-off"];
                let mut order = Self::plain(Action::EndExternal, SERVICE, words);
                input(&mut order, &json!(group));
                Ok(order)
            }
            ExternalOrder::LetIn {
                subject,
                account,
                roles,
            } => {
                known(roles)?;
                let words = vec!["external-let-in", name(account)?];
                let target = format!("account {account}");
                let mut order = Self::plain(Action::LetIn, &target, words);
                input(&mut order, &json!({ "subject": subject, "roles": roles }));
                Ok(order)
            }
            ExternalOrder::Unlink { account } => {
                let words = vec!["external-unlink", name(account)?];
                let target = format!("account {account}");
                Ok(Self::plain(Action::EndExternal, &target, words))
            }
        }
    }
}
