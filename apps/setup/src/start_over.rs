//! Makes one person the only administrator.

use std::path::Path;
use std::process::{Command, Stdio};

use qf_access::Role;
use qf_audit::{Entry, Journal, Step, Writer};
use qf_crypto::PublicKey;
use qf_login::Account;
use qf_quorum::{Change, State, change, read};
use qf_runtime::{Cube, refresh};
use qf_types::{ErrorCode, Failure, Id, OrFail};

use crate::place::PROGRAMS;
use crate::system::as_root;
use crate::{confirm, say};

/// Reads the name and the public key of the person. They hold every role but
/// must activate it before use. One person is enough to run the server.
pub fn administrator(name: &str, key: &Path) -> Result<Account, Failure> {
    let pem = std::fs::read(key).or_fail(ErrorCode::Invalid, "public key")?;
    Ok(Account {
        name: Id::parse(name).or_fail(ErrorCode::Invalid, "account name")?,
        key: Some(PublicKey::from_pem(&pem)?),
        roles: Role::ALL
            .iter()
            .map(|role| role.name().to_owned())
            .collect(),
        passkeys: Vec::new(),
        external: None,
    })
}

/// Records and carries out the change.
pub fn apply(account: &Account, action: &str) -> Result<State, Failure> {
    let entry = |step, detail: &str| Entry {
        actor: "root".to_owned(),
        action: action.to_owned(),
        target: format!("account {}", account.name),
        order: String::new(),
        step,
        detail: detail.to_owned(),
    };
    let detail = format!("key {}", account.key_name());
    Writer.record(entry(Step::Confirmed, &detail))?;
    let result = change(Change::StartOver(account.to_record()?));
    let step = if result.is_ok() {
        Step::Done
    } else {
        Step::Failed
    };
    let reason = result.as_ref().err().map(ToString::to_string);
    if Writer
        .record(entry(step, &reason.unwrap_or_default()))
        .is_err()
    {
        say("WARNING: the result could not be recorded in the audit");
    }
    result
}

/// Shows what will be lost, asks and starts over.
pub fn start_over(name: &str, key: &Path) -> Result<(), Failure> {
    as_root()?;
    let account = administrator(name, key)?;
    let now = match read() {
        Ok(state) => {
            let accounts: Vec<&str> = state.accounts.iter().map(|one| one.name()).collect();
            format!(
                "Forgets   accounts: {}, trusted image keys: {}, permitted connections: {}, \
                 ways to and from the internet: {}",
                if accounts.is_empty() {
                    "none".to_owned()
                } else {
                    accounts.join(", ")
                },
                state.image_keys.len(),
                state.connections.len(),
                state.exits.len() + state.doors().len()
            )
        }
        Err(failure) if failure.code() == ErrorCode::Stale => format!("Reason    {failure}"),
        Err(failure) => return Err(failure),
    };
    confirm(&format!(
        "{now}\n\
         Afterwards {} with key {} is the only administrator\n\
         Deletes   the certificates and private keys of all websites\n\
         Remains   Cubes keep running, the audit continues\n\
         Ends      all connections between Cubes and with the internet. A running Cube gets new ones only after \
         it was started again",
        account.name,
        account.key_name()
    ))?;
    let state = apply(&account, "start-over")?;
    say(&format!("{name} is now the only administrator"));
    end_connections()?;
    repair();
    if !state.protected {
        say("WARNING: no security chip is used, nobody notices a reset to an older state");
    }
    Ok(())
}

/// The access to the KMS may have been bound to a security chip that is gone.
/// The websites are gone, and so must be their private keys.
fn repair() {
    for order in ["kms-access", "sites-anew"] {
        let mut helper = Command::new(Path::new(PROGRAMS).join("current/qf-runtime"));
        let text = match helper.arg(order).stdin(Stdio::null()).output() {
            Ok(output) => [output.stdout, output.stderr].concat(),
            Err(error) => error.to_string().into_bytes(),
        };
        let text = String::from_utf8_lossy(&text);
        if !text.trim().is_empty() {
            say(&format!("WARNING: {}", text.trim()));
        }
    }
}

/// Lets every running Cube know that its permissions are gone. Without that,
/// open connections would continue for up to five minutes.
fn end_connections() -> Result<(), Failure> {
    let cubes = Cube::all()?;
    let gateway = Id::internet();
    for name in cubes.iter().map(Cube::name).chain([&gateway]) {
        if let Err(failure) = refresh(name) {
            say(&format!("WARNING: {failure}"));
        }
    }
    Ok(())
}
