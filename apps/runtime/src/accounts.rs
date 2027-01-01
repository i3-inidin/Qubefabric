//! Accounts and passkeys, as the local authority keeps them.

use qf_access::Role;
use qf_crypto::PublicKey;
use qf_login::{ADMINISTERING, Account, AccountRecord, Passkey};
use qf_quorum::{Change, State, change, read};
use qf_types::{ErrorCode, Failure, Id, OrFail};
use serde::Deserialize;

/// The rest of an order to add an account.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Wanted {
    key: String,
    roles: Vec<String>,
}

fn wanted(name: &str, input: &[u8]) -> Result<Account, Failure> {
    let wanted: Wanted = serde_json::from_slice(input).or_fail(ErrorCode::Invalid, "account")?;
    known(&wanted.roles)?;
    Ok(Account {
        name: Id::parse(name).or_fail(ErrorCode::Invalid, "account")?,
        key: Some(PublicKey::from_pem(wanted.key.as_bytes())?),
        roles: wanted.roles,
        passkeys: Vec::new(),
        external: None,
    })
}

fn known(roles: &[String]) -> Result<(), Failure> {
    let Some(role) = roles.iter().find(|role| Role::parse(role).is_none()) else {
        return Ok(());
    };
    let text = format!("there is no role {role:?}");
    Err(Failure::new(ErrorCode::Invalid, text))
}

fn find(state: &State, name: &str) -> Result<AccountRecord, Failure> {
    let mut accounts = state.accounts.iter();
    let found = accounts.find(|account| account.name() == name).cloned();
    found.ok_or_else(|| {
        let text = format!("there is no account {name}");
        Failure::new(ErrorCode::Invalid, text)
    })
}

fn passkey(account: &AccountRecord, name: &str) -> Option<Passkey> {
    let mut passkeys = account.passkeys.iter();
    passkeys.find(|passkey| passkey.name == name).cloned()
}

/// Says what adding an account means.
pub fn preview_add(name: &str, input: &[u8]) -> Result<String, Failure> {
    let account = wanted(name, input)?;
    if find(&read()?, name).is_ok() {
        let text = format!("there is an account {name} already");
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    let key = account.key_name();
    let roles = if account.roles.is_empty() {
        "none, this person can only look".to_owned()
    } else {
        account.roles.join(", ")
    };
    Ok(format!(
        "Add       account {name}\n\
         Key       {key}\n\
         Roles     {roles}\n\
         Effect    whoever has this key can sign in, see everything and activate these roles"
    ))
}

/// Adds an account.
pub fn add(name: &str, input: &[u8]) -> Result<String, Failure> {
    change(Change::AddAccount(wanted(name, input)?.to_record()?))?;
    Ok(format!("{name} can sign in from now on"))
}

/// Says what removing an account means.
pub fn preview_remove(name: &str) -> Result<String, Failure> {
    let state = read()?;
    let account = find(&state, name)?;
    if is_last(&state, name) {
        let text = format!("nobody else holds the role {ADMINISTERING}, so {name} has to stay");
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    let back = match account.groups() {
        Some(groups) => format!(
            "\nReturns   with the next sign-in, as long as {name} belongs to {}",
            groups.join(", ")
        ),
        None => String::new(),
    };
    Ok(format!(
        "Remove    account {name} with {} passkeys\n\
         Effect    sessions and rights of {name} end at once, running Cubes continue\n\
         Remaining {} other accounts{back}",
        account.passkeys.len(),
        state.accounts.len() - 1
    ))
}

/// Whether nobody else with a personal key decides about accounts.
fn is_last(state: &State, name: &str) -> bool {
    let mut administrators = state.accounts.iter().filter(|one| one.administers());
    administrators.all(|one| one.name() == name)
}

/// What is decided at the identity service cannot be changed here.
fn expect_own(account: &AccountRecord) -> Result<(), Failure> {
    let Some(groups) = account.groups() else {
        return Ok(());
    };
    let text = format!(
        "{} gets in through the group {}, so this is decided there",
        account.name(),
        groups.join(", ")
    );
    Err(Failure::new(ErrorCode::Invalid, text))
}

/// Removes an account.
pub fn remove(name: &str) -> Result<String, Failure> {
    change(Change::RemoveAccount(name.to_owned()))?;
    Ok(format!("{name} can no longer sign in"))
}

fn roles(input: &[u8]) -> Result<Vec<String>, Failure> {
    let roles: Vec<String> = serde_json::from_slice(input).or_fail(ErrorCode::Invalid, "roles")?;
    known(&roles)?;
    Ok(roles)
}

/// Says what other roles mean.
pub fn preview_roles(name: &str, input: &[u8]) -> Result<String, Failure> {
    let state = read()?;
    let present = find(&state, name)?;
    expect_own(&present)?;
    let present = present.roles;
    let wanted = roles(input)?;
    let missing = |from: &[String], others: &[String]| -> Vec<String> {
        let roles = from.iter().filter(|role| !others.contains(role));
        roles.cloned().collect()
    };
    let (gained, lost) = (missing(&wanted, &present), missing(&present, &wanted));
    if gained.is_empty() && lost.is_empty() {
        let text = format!("{name} holds exactly these roles already");
        return Err(Failure::new(ErrorCode::Invalid, text));
    }
    if lost.iter().any(|role| role == ADMINISTERING) && is_last(&state, name) {
        let text = format!("nobody else holds the role {ADMINISTERING}, so {name} has to keep it");
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    let mut text = format!("Account   {name}");
    if !gained.is_empty() {
        text.push_str(&format!("\nGets      {}", gained.join(", ")));
    }
    if !lost.is_empty() {
        text.push_str(&format!("\nLoses     {}, at once", lost.join(", ")));
    }
    text.push_str("\nEffect    a role only counts while it is activated. What was done stays");
    Ok(text)
}

/// Lets an account hold exactly these roles.
pub fn set_roles(name: &str, input: &[u8]) -> Result<String, Failure> {
    let roles = roles(input)?;
    let text = match roles.as_slice() {
        [] => format!("{name} holds no role any more and can only look"),
        roles => format!("{name} holds these roles: {}", roles.join(", ")),
    };
    change(Change::SetRoles(name.to_owned(), roles))?;
    Ok(text)
}

/// Says what another personal key means.
pub fn preview_key(name: &str, input: &[u8]) -> Result<String, Failure> {
    let present = find(&read()?, name)?;
    expect_own(&present)?;
    let present = Account::from_record(&present, None)?.key_name();
    let key = PublicKey::from_pem(input)?.fingerprint().to_string();
    if key == present {
        let text = "this is the key in use already";
        return Err(Failure::new(ErrorCode::Invalid, text));
    }
    Ok(format!(
        "Replace   the personal key of account {name}\n\
         Before    {present}, not accepted any more\n\
         Now       {key}\n\
         Effect    sessions opened with the former key end at once. Passkeys stay"
    ))
}

/// Uses another personal key from now on.
pub fn replace_key(name: &str, input: &[u8]) -> Result<String, Failure> {
    let key = PublicKey::from_pem(input)?;
    let pem = String::from_utf8(key.to_pem()?).or_fail(ErrorCode::Invalid, "public key")?;
    change(Change::ReplaceKey(name.to_owned(), pem))?;
    Ok(format!("{name} signs in with {} now", key.fingerprint()))
}

/// Says what an invitation means.
pub fn preview_invite(account: &str, name: &str) -> Result<String, Failure> {
    let record = find(&read()?, account)?;
    expect_own(&record)?;
    if passkey(&record, name).is_some() {
        let text = format!("there is a passkey {name} already");
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    Ok(format!(
        "Add       passkey {name} to account {account}\n\
         Effect    you get an address that is valid once and for a few minutes. Whoever\n\
         \u{20}         opens it can add a passkey, so do not pass it on\n\
         Limit     passkeys do not withstand quantum computers yet. Your personal key does{}",
        missing_certificate()?
    ))
}

/// A warning if the page behind the invitation does not work yet.
fn missing_certificate() -> Result<String, Failure> {
    let state = read()?;
    let missing =
        |name: &String| crate::proof::load(name).is_ok_and(|stored| stored.certificate.is_empty());
    Ok(match state.address.filter(missing) {
        Some(name) => format!("\nWait      until {name} has its certificate, see: qf server"),
        None => String::new(),
    })
}

/// Keeps a passkey that was created for an invitation.
pub fn add_passkey(account: &str, input: &[u8]) -> Result<String, Failure> {
    let passkey: Passkey = serde_json::from_slice(input).or_fail(ErrorCode::Invalid, "passkey")?;
    let text = format!("passkey {} was added to account {account}", passkey.name);
    change(Change::AddPasskey(account.to_owned(), passkey))?;
    Ok(text)
}

/// Says what removing a passkey means.
pub fn preview_remove_passkey(account: &str, name: &str) -> Result<String, Failure> {
    if passkey(&find(&read()?, account)?, name).is_none() {
        let text = format!("{account} has no passkey {name}");
        return Err(Failure::new(ErrorCode::Invalid, text));
    }
    Ok(format!(
        "Remove    passkey {name} from account {account}\n\
         Effect    it is not accepted any more, and sessions opened with it end at once"
    ))
}

/// Removes a passkey.
pub fn remove_passkey(account: &str, name: &str) -> Result<String, Failure> {
    change(Change::RemovePasskey(account.to_owned(), name.to_owned()))?;
    Ok(format!("passkey {name} is not accepted any more"))
}
