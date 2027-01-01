//! Says what changes about the identity service mean.

use qf_login::AccountRecord;
use qf_quorum::{State, read};
use qf_types::{ErrorCode, Failure, OrFail};

use super::talk::redirect;
use super::{dependent, group, invalid, names, newcomer, origins, own, service, wanted};
use crate::{input, unknown};

/// Says what an order would do.
pub fn check(words: &[&str]) -> Result<String, Failure> {
    let state = read()?;
    match words {
        ["external-set"] => preview_set(&state),
        ["external-off"] => {
            let issuer = &service(&state)?.issuer;
            Ok(format!(
                "End       sign-in through {issuer}{}\n\
                 Stays     everybody with a personal key or a passkey gets in as before",
                lost(&state)
            ))
        }
        ["external-group"] => {
            let group = group(&state)?;
            let service = service(&state)?;
            let mut before = service.groups.iter().filter(|one| one.name == group.name);
            let before = before.next().map_or_else(String::new, |one| {
                format!("\nBefore    {}", names(&one.roles))
            });
            Ok(format!(
                "Group     {}\n\
                 Roles     {}{before}\n\
                 Effect    everybody in this group can sign in, see everything and activate these\n\
                 \u{20}         roles. Who belongs to it is decided at {}\n\
                 From      their next sign-in on, after {} min at the latest",
                group.name,
                names(&group.roles),
                service.issuer,
                service.minutes
            ))
        }
        ["external-group-off"] => {
            let name: String =
                serde_json::from_slice(&input()?).or_fail(ErrorCode::Invalid, "group")?;
            if !service(&state)?.groups.iter().any(|one| one.name == name) {
                return invalid(format!("the group {name} is not let in anyway"));
            }
            Ok(format!(
                "Group     {name}\n\
                 Effect    its members lose what it gave them at once. Who belongs to no other\n\
                 \u{20}         group that is let in is signed out"
            ))
        }
        ["external-let-in", account] => preview_let_in(&state, account),
        ["external-unlink", account] => {
            let record = own(&state, account)?;
            if record.external.is_none() {
                return invalid(format!("no identity service vouches for {account} anyway"));
            }
            let rest = if record.has_key() || !record.passkeys.is_empty() {
                "they still get in with their personal key or a passkey"
            } else {
                "WARNING: nothing else lets them in. You can also remove the account"
            };
            Ok(format!(
                "Account   {account}\n\
                 Effect    the identity service does not open it any more, sessions opened that\n\
                 \u{20}         way end at once\n\
                 Stays     {rest}"
            ))
        }
        _ => Err(unknown()),
    }
}

fn preview_set(state: &State) -> Result<String, Failure> {
    let (new, secret) = wanted(state)?;
    let origins = origins(state);
    let places: Vec<String> = origins.iter().map(|origin| redirect(origin)).collect();
    let places = places.join("\n          ");
    let secret = if secret.is_empty() {
        "without a secret"
    } else {
        "with a secret"
    };
    let dated = if new.dated {
        "it has to say when somebody has proven themselves (auth_time), and that must just\n\
         \u{20}         have happened"
    } else {
        "WARNING: it does not have to say when somebody has proven themselves. A browser\n\
         \u{20}         that is still signed in there may be enough"
    };
    let another = state.service.as_ref();
    let another = another.filter(|one| one.issuer != new.issuer);
    let another = another.map_or_else(String::new, |one| {
        format!("\nBefore    {}{}", one.issuer, lost(state))
    });
    Ok(format!(
        "Service   {}{another}\n\
         As        {}, {secret}\n\
         Yours     allow these addresses there for the way back:\n\
         \u{20}         {places}\n\
         Asks for  {}\n\
         Groups    from the field {}\n\
         Session   ends after {} min, then the service is asked again\n\
         Confirm   {dated}\n\
         Effect    nobody gets in by this alone. You let in single people or groups\n\
         Stays     everybody with a personal key or a passkey gets in without this service",
        new.issuer, new.client, new.scopes, new.claim, new.minutes
    ))
}

/// Who cannot get in any more without the service.
fn lost(state: &State) -> String {
    let dependent = dependent(state);
    if dependent.is_empty() {
        return String::new();
    }
    let names: Vec<&str> = dependent.iter().map(|one| one.name()).collect();
    format!(
        "\nEnds      what it opened for: {}. Accounts of members of a group are removed",
        names.join(", ")
    )
}

fn preview_let_in(state: &State, account: &str) -> Result<String, Failure> {
    let ((external, roles), name) = newcomer(state)?;
    let mut accounts = state.accounts.iter();
    let Some(present) = accounts.find(|one| one.name() == account) else {
        return Ok(format!(
            "Let in    {name}, {} at {}\n\
             Account   {account}, a new one\n\
             Roles     {}\n\
             Effect    this person can sign in through the service, see everything and activate\n\
             \u{20}         these roles",
            external.subject,
            external.issuer,
            names(&roles)
        ));
    };
    own(state, account)?;
    if present.external.is_some() {
        return invalid(format!("the service vouches for {account} already"));
    }
    if !roles.is_empty() {
        return invalid(format!(
            "there is an account {account} already. It keeps its roles, so please choose none"
        ));
    }
    Ok(format!(
        "Let in    {name}, {} at {}\n\
         Account   {account}, which exists already\n\
         Roles     {}\n\
         Effect    from now on, this service opens the account as well. Whoever controls the\n\
         \u{20}         service could use these roles",
        external.subject,
        external.issuer,
        names(&present.roles)
    ))
}
