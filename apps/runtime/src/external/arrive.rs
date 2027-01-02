//! People who sign in through the identity service.

use qf_audit::{Entry, Journal, Step, Writer};
use qf_login::{AccountRecord, External, Person};
use qf_quorum::{Change, State, change, read};
use qf_types::{ErrorCode, Failure, Id, OrFail};
use serde_json::json;

use super::{Attempt, ask, service, waiting};
use crate::input;

/// Finds out who wants to sign in, and keeps the accounts of members of groups up to
/// date.
pub(super) fn sign_in() -> Result<String, Failure> {
    let attempt: Attempt =
        serde_json::from_slice(&input()?).or_fail(ErrorCode::Invalid, "attempt")?;
    let state = read()?;
    let person = ask(&state, &attempt, false)?;
    let issuer = &service(&state)?.issuer;
    let present = state.accounts.iter().find(|one| {
        let external = one.external.as_ref();
        external.is_some_and(|one| one.issuer == *issuer && one.subject == person.subject)
    });
    let welcome = |account: &str| {
        let found = json!({ "account": account, "subject": person.subject });
        Ok(found.to_string())
    };
    match present {
        Some(one) if one.groups().is_none_or(|groups| groups == person.groups) => {
            welcome(one.name())
        }
        // Nobody has let this person in, neither alone nor with a group.
        None if person.groups.is_empty() => {
            waiting::add(&person)?;
            Err(Failure::new(
                ErrorCode::Denied,
                format!(
                    "this server does not know {} yet. Whoever decides about its accounts can \
                     let you in now, under User management, Identity service",
                    person.name
                ),
            ))
        }
        present => {
            let account = match present {
                Some(one) => Id::parse(one.name()).or_fail(ErrorCode::Invalid, "account")?,
                None => free_name(&state, &person.name),
            };
            let external = External {
                issuer: issuer.clone(),
                subject: person.subject.clone(),
                groups: Some(person.groups.clone()),
            };
            let record = AccountRecord::outside(&account, external, Vec::new());
            let result = change(Change::SeeMember(record));
            note(account.as_str(), &person, result.is_ok())?;
            result?;
            if person.groups.is_empty() {
                let text = "you belong to no group any more that gets in here";
                return Err(Failure::new(ErrorCode::Denied, text));
            }
            welcome(account.as_str())
        }
    }
}

/// Nobody has ordered this, but it changes who may do what.
fn note(account: &str, person: &Person, done: bool) -> Result<(), Failure> {
    let groups = match person.groups.as_slice() {
        [] => "no group any more".to_owned(),
        groups => groups.join(", "),
    };
    Writer.record(Entry {
        actor: "server".to_owned(),
        action: "see-groups".to_owned(),
        target: format!("account {account}"),
        order: String::new(),
        step: if done { Step::Done } else { Step::Failed },
        detail: format!("{}: {groups}", person.name),
    })
}

/// A name for an account that is made of one for people.
fn free_name(state: &State, name: &str) -> Id {
    let name = name.split('@').next().unwrap_or_default();
    let name = name.to_ascii_lowercase();
    let name = name.replace(
        |c: char| !c.is_ascii_lowercase() && !c.is_ascii_digit(),
        "-",
    );
    let name: String = name.trim_matches('-').chars().take(40).collect();
    let name = match name.trim_end_matches('-') {
        "" => "person",
        name => name,
    };
    let taken = |wanted: &str| state.accounts.iter().any(|one| one.name() == wanted);
    let others = (2_u32..).map(|number| format!("{name}-{number}"));
    let mut names = std::iter::once(name.to_owned()).chain(others);
    let free = names.find(|name| !taken(name)).unwrap_or_default();
    Id::parse(&free).unwrap_or_else(|_| Id::internet())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everybody_gets_a_name_of_their_own() {
        let mut state = State::default();
        let mut name = |text: &str| {
            let name = free_name(&state, text);
            let external = External {
                issuer: String::new(),
                subject: text.to_owned(),
                groups: None,
            };
            let record = AccountRecord::outside(&name, external, Vec::new());
            state.accounts.push(record);
            name.to_string()
        };
        assert_eq!(name("Kim.Lee@example.org"), "kim-lee");
        assert_eq!(name("kim lee"), "kim-lee-2");
        assert_eq!(name("@"), "person");
        assert_eq!(name("../ä"), "person-2");
        assert_eq!(name(&"a".repeat(90)), "a".repeat(40));
    }
}
