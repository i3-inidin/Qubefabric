//! Signing in through an identity service elsewhere, as `OpenID` Connect defines it.
//!
//! It only says who somebody is. Who gets in and what they may do is decided here:
//! for single people, or for groups of the service.

use qf_crypto::Purpose;
use qf_crypto::bytes::{read_web_text, web_text};
use qf_types::{ErrorCode, Failure};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Roles that no group can give. Whoever keeps the groups elsewhere could otherwise
/// take this server over.
pub const LOCAL_ROLES: [&str; 2] = ["accounts", "image-trust"];
/// A session opened this way ends after this time, unless decided otherwise. Only then
/// does the service say anew whether somebody still belongs to a group.
pub const USUAL_MINUTES: u64 = 60;
/// Whoever confirms something must have proven themselves within so many seconds.
const RECENTLY: u64 = 5 * 60;
/// Clocks may differ by so many seconds.
const TOLERANCE: u64 = 60;

/// The identity service, without the secret of this server there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Service {
    /// Its address. It is part of every answer.
    pub issuer: String,
    /// Where people sign in.
    pub authorize: String,
    /// Where this server asks who it was.
    pub token: String,
    /// Name of this server there.
    pub client: String,
    /// Whether that and the secret are sent like name and password.
    pub basic: bool,
    /// What the service is asked to tell, with spaces in between.
    pub scopes: String,
    /// The field with the groups in its answer.
    pub claim: String,
    /// Longest duration of a session.
    pub minutes: u64,
    /// Whether confirming needs the moment at which somebody has proven themselves.
    pub dated: bool,
    /// The only certificate that vouches for it, in PEM form. Empty: those of the system.
    pub authority: String,
    /// The groups whose members get in.
    pub groups: Vec<Group>,
}

/// A group of the service, and what its members may activate here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Group {
    /// Exactly as the service names it.
    pub name: String,
    /// Names of the roles.
    pub roles: Vec<String>,
}

/// Who an account is at the service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct External {
    /// Address of the service.
    pub issuer: String,
    /// The name that never changes there and is never used for somebody else.
    pub subject: String,
    /// The groups through which this person got in. Nothing if they were let in as a
    /// person.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub groups: Option<Vec<String>>,
}

/// What the service says about somebody.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    /// Their unchangeable name.
    pub subject: String,
    /// A name for people to read. It proves nothing.
    pub name: String,
    /// Those of their groups that are known here.
    pub groups: Vec<String>,
}

impl Service {
    /// All roles that these groups give.
    #[must_use]
    pub fn roles(&self, groups: &[String]) -> Vec<String> {
        let known = self.groups.iter().filter(|one| groups.contains(&one.name));
        let mut roles: Vec<String> = known.flat_map(|one| one.roles.clone()).collect();
        roles.retain(|role| !LOCAL_ROLES.contains(&role.as_str()));
        roles.sort();
        roles.dedup();
        roles
    }

    /// Reads who somebody is. The answer must have come from the service itself over a
    /// protected connection: that proves its origin, so its signature is not needed.
    /// It counts for this number only, and for a `confirmation` only if the person has
    /// just proven themselves.
    ///
    /// # Errors
    ///
    /// `Denied` if the answer is not for this.
    pub fn read(
        &self,
        answer: &str,
        nonce: &str,
        now: u64,
        confirmation: bool,
    ) -> Result<Person, Failure> {
        let claims = answer.split('.').nth(1).and_then(read_web_text);
        let claims = claims.and_then(|data| serde_json::from_slice::<Value>(&data).ok());
        let claims = claims.ok_or_else(|| refused("its answer cannot be read"))?;
        let text = |name: &str| claims[name].as_str().unwrap_or_default();
        let time = |name: &str| claims[name].as_u64();
        if text("iss") != self.issuer {
            return Err(refused("its answer names another service"));
        }
        let meant = match &claims["aud"] {
            Value::String(one) => *one == self.client,
            // With more than one, it has to say who has asked.
            Value::Array(all) => {
                all.iter().any(|one| *one == self.client)
                    && (all.len() == 1 || text("azp") == self.client)
            }
            _ => false,
        };
        if !meant {
            return Err(refused("its answer is for somebody else"));
        }
        if time("exp").is_none_or(|end| end + TOLERANCE < now) {
            return Err(refused("its answer is too old, or the clocks differ"));
        }
        if text("nonce") != nonce {
            return Err(refused("its answer belongs to another attempt"));
        }
        if confirmation {
            match time("auth_time") {
                Some(at) if at + RECENTLY < now => {
                    return Err(refused("it did not ask who you are again"));
                }
                None if self.dated => {
                    let text = "it does not say when you have proven yourself. It has to send \
                                auth_time for this";
                    return Err(refused(text));
                }
                _ => {}
            }
        }
        let subject = text("sub").to_owned();
        if subject.is_empty() || subject.len() > 255 {
            return Err(refused("its answer names nobody"));
        }
        let names = ["preferred_username", "email", "name"];
        let name = names.map(text).into_iter().find(|name| !name.is_empty());
        let groups = match &claims[self.claim.as_str()] {
            Value::String(one) => vec![one.as_str()],
            Value::Array(all) => all.iter().filter_map(Value::as_str).collect(),
            _ => Vec::new(),
        };
        let known = self.groups.iter().map(|one| &one.name);
        Ok(Person {
            name: name.unwrap_or(&subject).chars().take(100).collect(),
            groups: known
                .filter(|name| groups.contains(&name.as_str()))
                .cloned()
                .collect(),
            subject,
        })
    }
}

/// The number that ties an answer of the service to exactly this content.
#[must_use]
pub fn nonce(purpose: Purpose, content: &[u8]) -> String {
    web_text(&purpose.challenge(content))
}

fn refused(reason: &str) -> Failure {
    let text = format!("the identity service cannot be believed: {reason}");
    Failure::new(ErrorCode::Denied, text)
}

impl Group {
    /// Checks a choice.
    ///
    /// # Errors
    ///
    /// `Invalid` if the group has no name, or is to give a role that only people here can.
    pub fn check(&self) -> Result<(), Failure> {
        let name = &self.name;
        let length = (1..=255).contains(&name.len());
        if !length || name.chars().any(char::is_control) {
            let text = "please give the name of the group";
            return Err(Failure::new(ErrorCode::Invalid, text));
        }
        let Some(role) = LOCAL_ROLES
            .iter()
            .find(|role| self.roles.iter().any(|one| one == *role))
        else {
            return Ok(());
        };
        let text = format!(
            "a group cannot give the role {role}: whoever keeps the groups could take this \
             server over. Give it to a person instead"
        );
        Err(Failure::new(ErrorCode::Invalid, text))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const NOW: u64 = 1_800_000_000;

    fn service() -> Service {
        let group = |name: &str, roles: &[&str]| Group {
            name: name.to_owned(),
            roles: roles.iter().map(|&role| role.to_owned()).collect(),
        };
        Service {
            issuer: "https://id.example.org".to_owned(),
            authorize: "https://id.example.org/authorize".to_owned(),
            token: "https://id.example.org/token".to_owned(),
            client: "server".to_owned(),
            basic: false,
            scopes: "openid".to_owned(),
            claim: "groups".to_owned(),
            minutes: USUAL_MINUTES,
            dated: true,
            authority: String::new(),
            groups: vec![
                group("operators", &["operation", "logs"]),
                group("watchers", &[]),
                group("all", &["operation", "accounts"]),
            ],
        }
    }

    fn answer(changes: &Value) -> String {
        let mut claims = json!({
            "iss": "https://id.example.org", "aud": "server", "exp": NOW + 60, "nonce": "n",
            "sub": "one", "email": "kim@example.org", "groups": ["operators", "others"],
            "auth_time": NOW - 10,
        });
        for (name, value) in changes.as_object().unwrap() {
            claims[name.as_str()] = value.clone();
        }
        format!("e30.{}.", web_text(claims.to_string().as_bytes()))
    }

    #[test]
    fn an_answer_counts_only_for_what_it_was_made_for() {
        let read = |changes: Value| service().read(&answer(&changes), "n", NOW, true);
        let person = read(json!({})).unwrap();
        assert_eq!(
            (person.subject.as_str(), person.name.as_str()),
            ("one", "kim@example.org")
        );
        assert_eq!(person.groups, ["operators"]);
        assert!(read(json!({ "aud": ["server"] })).is_ok());
        assert!(read(json!({ "aud": ["server", "b"], "azp": "server" })).is_ok());
        for wrong in [
            json!({ "iss": "https://other.example.org" }),
            json!({ "aud": "other" }),
            json!({ "aud": ["server", "other"] }),
            json!({ "exp": NOW - 120 }),
            json!({ "exp": null }),
            json!({ "nonce": "other" }),
            json!({ "nonce": null }),
            json!({ "sub": "" }),
            json!({ "auth_time": NOW - 600 }),
            json!({ "auth_time": null }),
        ] {
            assert!(read(wrong.clone()).is_err(), "{wrong}");
        }
        for wrong in ["", "a", "a.b.c", "a.e30.c"] {
            assert!(service().read(wrong, "n", NOW, false).is_err());
        }
        // For signing in, it does not matter when somebody has proven themselves.
        let old = answer(&json!({ "auth_time": NOW - 600 }));
        assert!(service().read(&old, "n", NOW, false).is_ok());
    }

    #[test]
    fn groups_give_roles_but_never_the_server_itself() {
        let roles = |groups: &[&str]| {
            let groups: Vec<String> = groups.iter().map(|&one| one.to_owned()).collect();
            service().roles(&groups)
        };
        assert_eq!(roles(&["operators", "all"]), ["logs", "operation"]);
        assert_eq!(roles(&["all"]), ["operation"]);
        assert!(roles(&["watchers", "unknown"]).is_empty());
        assert!(service().groups[0].check().is_ok());
        assert!(service().groups[2].check().is_err());
    }
}
