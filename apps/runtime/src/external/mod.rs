//! An identity service elsewhere that vouches for people.
//!
//! It is always optional: whoever has a personal key or a passkey gets in without it.

mod arrive;
mod preview;
mod talk;
mod waiting;

use std::fs::{self, DirBuilder};
use std::io::ErrorKind;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

use qf_access::Role;
use qf_crypto::Certificate;
use qf_login::{AccountRecord, External, Group, LONGEST_MINUTES, Person, Service, USUAL_MINUTES};
use qf_protocol::{ORIGIN, Voucher, open_origin};
use qf_quorum::{Change, State, change, read};
use qf_service::DATA;
use qf_types::{ErrorCode, Failure, Id, OrFail, date};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::care::save;
use crate::hidden::Hidden;
use crate::{input, unknown};
use arrive::sign_in;
pub use preview::check;
use talk::{discover, exchange, is_address, redirect};

const WHAT: &str = "the identity service";

/// What comes with an order.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Wanted {
    issuer: String,
    client: String,
    secret: String,
    scopes: String,
    claim: String,
    minutes: Option<u64>,
    dated: Option<bool>,
    authority: String,
}

/// What a browser brings back, and what it was obtained for.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Attempt {
    voucher: Voucher,
    nonce: String,
    #[serde(default)]
    subject: String,
}

/// Somebody who is to be let in.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Newcomer {
    subject: String,
    roles: Vec<String>,
}

/// The secret of this server at the service with this address.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Secret {
    issuer: String,
    client: String,
    secret: String,
}

fn place() -> PathBuf {
    Path::new(DATA).join("external")
}

fn invalid<T>(text: impl Into<String>) -> Result<T, Failure> {
    Err(Failure::new(ErrorCode::Invalid, text.into()))
}

fn service(state: &State) -> Result<&Service, Failure> {
    let missing = || Failure::new(ErrorCode::Invalid, "there is no identity service");
    state.service.as_deref().ok_or_else(missing)
}

impl Secret {
    fn load(issuer: &str, client: &str) -> Result<String, Failure> {
        let data = match fs::read(place().join("secret.json")) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(String::new()),
            data => data.or_fail(ErrorCode::Unavailable, WHAT)?,
        };
        let hidden: Hidden =
            serde_json::from_slice(&data).or_fail(ErrorCode::UnknownOutcome, WHAT)?;
        let secret: Self =
            serde_json::from_slice(&hidden.open()?).or_fail(ErrorCode::UnknownOutcome, WHAT)?;
        // It is not shown to anybody else.
        let fits = secret.issuer == issuer && secret.client == client;
        Ok(if fits { secret.secret } else { String::new() })
    }

    fn store(&self) -> Result<(), Failure> {
        let mut folder = DirBuilder::new();
        let created = folder.recursive(true).mode(0o700).create(place());
        created.or_fail(ErrorCode::Unavailable, WHAT)?;
        let data = serde_json::to_vec(self).or_fail(ErrorCode::Invalid, WHAT)?;
        save(&place().join("secret.json"), &Hidden::new(&data)?)
    }
}

/// Whether this is about the identity service.
pub fn knows(words: &[&str]) -> bool {
    let first = words.first().copied().unwrap_or_default();
    first == "external" || first.starts_with("external-")
}

/// Names the state an order depends on.
pub fn base() -> Result<String, Failure> {
    let state = read()?;
    Ok(format!("{}/{}/{}", state.host, state.epoch, state.revision))
}

/// Reads an order to connect to a service, and asks that about itself.
fn wanted(state: &State) -> Result<(Service, String), Failure> {
    let wanted: Wanted =
        serde_json::from_slice(&input()?).or_fail(ErrorCode::Invalid, "identity service")?;
    let or = |text: &str, usual: &str| match text.trim() {
        "" => usual.to_owned(),
        text => text.to_owned(),
    };
    let (issuer, client) = (or(&wanted.issuer, ""), or(&wanted.client, ""));
    if !is_address(&issuer) {
        return invalid("please give the full address of the service, it begins with https://");
    }
    if client.is_empty() || client.chars().any(char::is_control) {
        return invalid("please give the name of this server at the service (client ID)");
    }
    let minutes = wanted.minutes.unwrap_or(USUAL_MINUTES);
    if !(5..=LONGEST_MINUTES).contains(&minutes) {
        return invalid(format!(
            "a session can last from 5 to {LONGEST_MINUTES} minutes"
        ));
    }
    let scopes = or(&wanted.scopes, "openid profile email");
    if !scopes.split(' ').any(|scope| scope == "openid") {
        return invalid("the scopes must contain openid, or the service says nothing about people");
    }
    if !wanted.authority.is_empty() {
        Certificate::from_pem(wanted.authority.as_bytes())?;
    }
    let secret = match wanted.secret.trim() {
        "" => Secret::load(&issuer, &client)?,
        secret => secret.to_owned(),
    };
    let about = discover(&issuer, &wanted.authority)?;
    let before = state.service.as_ref().filter(|one| one.issuer == issuer);
    let service = Service {
        authorize: about.authorize,
        token: about.token,
        client,
        basic: about.basic,
        scopes,
        claim: or(&wanted.claim, "groups"),
        minutes,
        dated: wanted.dated.unwrap_or(true),
        authority: wanted.authority,
        groups: before.map_or_else(Vec::new, |one| one.groups.clone()),
        issuer,
    };
    Ok((service, secret))
}

/// Every address under which people open the web interface.
fn origins(state: &State) -> Vec<String> {
    let open = state.address.as_deref().map(open_origin);
    open.into_iter().chain([ORIGIN.to_owned()]).collect()
}

fn names(roles: &[String]) -> String {
    match roles {
        [] => "none, they can only look".to_owned(),
        roles => roles.join(", "),
    }
}

/// Accounts that depend on the service.
fn dependent(state: &State) -> Vec<&AccountRecord> {
    let accounts = state.accounts.iter();
    accounts.filter(|one| one.external.is_some()).collect()
}

fn group(state: &State) -> Result<Group, Failure> {
    let group: Group = serde_json::from_slice(&input()?).or_fail(ErrorCode::Invalid, "group")?;
    group.check()?;
    if let Some(role) = group.roles.iter().find(|role| Role::parse(role).is_none()) {
        return invalid(format!("there is no role {role:?}"));
    }
    if service(state)?.groups.contains(&group) {
        return invalid(format!(
            "the group {} has exactly these roles already",
            group.name
        ));
    }
    Ok(group)
}

fn own<'a>(state: &'a State, name: &str) -> Result<&'a AccountRecord, Failure> {
    let mut accounts = state.accounts.iter();
    match accounts.find(|one| one.name() == name) {
        None => invalid(format!("there is no account {name}")),
        Some(one) if one.groups().is_some() => invalid(format!(
            "{name} gets in through a group, so this is decided there"
        )),
        Some(one) => Ok(one),
    }
}

/// Who is to be let in, and how they are called.
fn newcomer(state: &State) -> Result<((External, Vec<String>), String), Failure> {
    let who: Newcomer = serde_json::from_slice(&input()?).or_fail(ErrorCode::Invalid, "person")?;
    let service = service(state)?;
    let waiting = waiting::all()?;
    let Some(visitor) = waiting.iter().find(|one| one.subject == who.subject) else {
        return invalid(
            "nobody with this name has tried to sign in lately. Ask the person to try it once",
        );
    };
    let external = External {
        issuer: service.issuer.clone(),
        subject: who.subject,
        groups: None,
    };
    Ok(((external, who.roles), visitor.name.clone()))
}

/// Carries an order out.
pub fn run(words: &[&str]) -> Result<String, Failure> {
    match words {
        ["external"] => describe(),
        ["external-sign-in"] => sign_in(),
        ["external-confirm"] => {
            let attempt: Attempt =
                serde_json::from_slice(&input()?).or_fail(ErrorCode::Invalid, "attempt")?;
            let person = ask(&read()?, &attempt, true)?;
            if person.subject == attempt.subject {
                return Ok("confirmed".to_owned());
            }
            let text = format!("somebody else has signed in there: {}", person.name);
            Err(Failure::new(ErrorCode::Denied, text))
        }
        ["external-set"] => {
            let (service, secret) = wanted(&read()?)?;
            let stored = Secret {
                issuer: service.issuer.clone(),
                client: service.client.clone(),
                secret,
            };
            stored.store()?;
            let text = format!("{} can vouch for people now", service.issuer);
            change(Change::SetService(Some(Box::new(service))))?;
            waiting::clear();
            Ok(text)
        }
        ["external-off"] => {
            change(Change::SetService(None))?;
            waiting::clear();
            let _ = fs::remove_file(place().join("secret.json"));
            Ok("no identity service vouches for anybody any more".to_owned())
        }
        ["external-group"] => {
            let group = group(&read()?)?;
            let text = format!("members of {} can sign in", group.name);
            change(Change::SetGroup(group))?;
            Ok(text)
        }
        ["external-group-off"] => {
            let name: String =
                serde_json::from_slice(&input()?).or_fail(ErrorCode::Invalid, "group")?;
            let text = format!("the group {name} gives nothing any more");
            change(Change::RemoveGroup(name))?;
            Ok(text)
        }
        ["external-let-in", account] => {
            let ((external, roles), name) = newcomer(&read()?)?;
            let account = Id::parse(account).or_fail(ErrorCode::Invalid, "account")?;
            let subject = external.subject.clone();
            let record = AccountRecord::outside(&account, external, roles);
            change(Change::LetIn(record))?;
            waiting::remove(&subject)?;
            Ok(format!("{name} can sign in as {account}"))
        }
        ["external-unlink", account] => {
            change(Change::Unlink((*account).to_owned()))?;
            Ok(format!(
                "no identity service opens the account {account} any more"
            ))
        }
        _ => Err(unknown()),
    }
}

fn ask(state: &State, attempt: &Attempt, confirmation: bool) -> Result<Person, Failure> {
    let service = service(state)?;
    if !origins(state).contains(&attempt.voucher.origin) {
        let text = "this page is not one of this server";
        return Err(Failure::new(ErrorCode::Denied, text));
    }
    let secret = Secret::load(&service.issuer, &service.client)?;
    exchange(
        service,
        &secret,
        &attempt.voucher,
        &attempt.nonce,
        confirmation,
    )
}

/// Everything about it for people.
fn describe() -> Result<String, Failure> {
    let state = read()?;
    let Some(service) = &state.service else {
        return Ok("no identity service vouches for people, see: qf external set".to_owned());
    };
    let mut lines = vec![
        format!("Service   {} as {}", service.issuer, service.client),
        format!("Session   ends after {} min", service.minutes),
    ];
    for origin in origins(&state) {
        lines.push(format!("Way back  {}", redirect(&origin)));
    }
    for group in &service.groups {
        lines.push(format!("Group     {}: {}", group.name, names(&group.roles)));
    }
    for account in dependent(&state) {
        let how = match account.groups() {
            Some(groups) => format!("through {}", groups.join(", ")),
            None => "let in as a person".to_owned(),
        };
        lines.push(format!("Account   {}, {how}", account.name()));
    }
    for one in waiting::all()? {
        lines.push(format!(
            "Waiting   {}, {}, {} UTC",
            one.subject,
            one.name,
            date(one.at)
        ));
    }
    Ok(lines.join("\n"))
}

/// The same for user interfaces.
pub fn data(state: &State) -> Result<Value, Failure> {
    let places: Vec<String> = origins(state).iter().map(|one| redirect(one)).collect();
    let service = state.service.as_ref().map(|service| {
        json!({
            "issuer": service.issuer,
            "client": service.client,
            "scopes": service.scopes,
            "claim": service.claim,
            "minutes": service.minutes,
            "dated": service.dated,
            "authority": service.authority,
            "groups": service.groups,
        })
    });
    Ok(json!({ "service": service, "places": places, "waiting": waiting::all()? }))
}
