//! The name under which the web interface is reached from the internet.
//!
//! `qf-web` receives those who come through it. It gets the certificate and its
//! private key in a file in memory that nobody else can read.

use std::fs;
use std::io::ErrorKind;
use std::num::NonZeroU16;
use std::os::unix::fs::chown;
use std::path::Path;

use qf_capability::{Port, Site};
use qf_login::Account;
use qf_protocol::{OPEN_PORT, open_origin};
use qf_quorum::{Change, State, change, read};
use qf_service::{Service, WEB_CERTIFICATE, store};
use qf_types::{ErrorCode, Failure, OrFail};
use serde_json::{Value, json};

use crate::proof::{Proof, load, open};
use crate::{certificates, ports, proof, sites};

const WHAT: &str = "cannot hand the certificate to the web interface";

/// Whether a website with this name has a certificate already. It is used for both.
fn is_shared(state: &State, name: &str) -> bool {
    state.sites.iter().any(|site| site.name == name)
}

/// Says what a new address means.
pub fn preview_set(name: &str, proof: &Proof) -> Result<String, Failure> {
    let state = read()?;
    if state.address.is_none() {
        ports::is_free(Port::tcp(
            NonZeroU16::new(OPEN_PORT).unwrap_or(NonZeroU16::MIN),
        ))?;
    }
    let certificate = if proof.automatic && is_shared(&state, name) {
        "is the one of the website with this name".to_owned()
    } else {
        proof.describe()?
    };
    let present = state.address.as_deref();
    let before = present.filter(|present| *present != name);
    let before = before.map_or_else(String::new, |present| {
        format!("\nBefore    {}", open_origin(present))
    });
    let lost = lost(&state, Some(name))?;
    Ok(format!(
        "Open      the web interface for everybody who can reach this server, at\n\
         \u{20}         {}{before}\n\
         Sign in   only with a passkey. Each one is bound to the address where it was\n\
         \u{20}         added{lost}\n\
         Proof     certificate {certificate}\n\
         Ports     {OPEN_PORT} for the web interface. 80 while a certificate is fetched, or\n\
         \u{20}         always if there are websites\n\
         Yours     that the name leads to this server, and that the firewalls on and in\n\
         \u{20}         front of it let both ports through",
        open_origin(name)
    ))
}

/// Says what its end means.
pub fn preview_clear() -> Result<String, Failure> {
    let state = read()?;
    let Some(name) = &state.address else {
        let text = "the web interface is only reached through a tunnel anyway";
        return Err(Failure::new(ErrorCode::Invalid, text));
    };
    Ok(format!(
        "Close     {}\n\
         Effect    the web interface is only reached through a tunnel from now on, see:\n\
         \u{20}         docs/web.md. Whoever uses it at this address is cut off{}",
        open_origin(name),
        lost(&state, None)?
    ))
}

/// The passkeys that end with a change of the address, for a preview.
fn lost(state: &State, address: Option<&str>) -> Result<String, Failure> {
    let mut lost = Vec::new();
    for record in &state.accounts {
        let account = Account::from_record(record, None)?;
        let ending = account.passkeys.iter().filter(|one| !one.fits(address));
        lost.extend(ending.map(|one| format!("{} of {}", one.name, account.name)));
    }
    if lost.is_empty() {
        return Ok(String::new());
    }
    Ok(format!(
        "\nRemoved   passkeys for the former address: {}",
        lost.join(", ")
    ))
}

/// Uses this name from now on. The same one again means another attempt.
pub fn set(name: &str, proof: &Proof) -> Result<String, Failure> {
    let _lock = sites::alone()?;
    let before = read()?;
    if !proof.automatic || !is_shared(&before, name) {
        proof.store(name)?;
    }
    certificates::forget(name);
    let state = if before.address.as_deref() == Some(name) {
        before
    } else {
        change(Change::SetAddress(Some(name.to_owned()))).inspect_err(|_| {
            // Removes a private key that nobody needs.
            sites::settle(&before);
        })?
    };
    let left = sites::settle(&state);
    let text = if load(name)?.certificate.is_empty() {
        format!(
            "the web interface will be at {}\n\
             Note      its certificate is being fetched, see: qf server",
            open_origin(name)
        )
    } else {
        format!("the web interface is at {}", open_origin(name))
    };
    Ok(sites::with(&text, &left))
}

/// Only lets programs on this server reach the web interface.
pub fn clear() -> Result<String, Failure> {
    let _lock = sites::alone()?;
    let state = change(Change::SetAddress(None))?;
    let left = sites::settle(&state);
    let text = "the web interface is only reached through a tunnel now";
    Ok(sites::with(text, &left))
}

/// Gives `qf-web` what it needs, if it does not have it yet.
pub fn hand_over(state: &State) -> Result<(), Failure> {
    let file = Path::new(WEB_CERTIFICATE);
    let stored = state.address.as_deref().map(|name| (name, load(name)));
    let (name, certificate) = match stored {
        Some((name, stored)) => (name, stored?.certificate),
        None => ("", String::new()),
    };
    if certificate.is_empty() {
        return match fs::remove_file(file) {
            Err(error) if error.kind() != ErrorKind::NotFound => {
                Err(error).or_fail(ErrorCode::Unavailable, WHAT)
            }
            _ => Ok(()),
        };
    }
    let present: Option<Value> = fs::read(file)
        .ok()
        .and_then(|data| serde_json::from_slice(&data).ok());
    if present.is_some_and(|one| one["name"] == name && one["certificate"] == certificate) {
        return Ok(());
    }
    let pair = open(name)?;
    let data = json!({ "name": name, "certificate": pair.certificate, "key": pair.key });
    let user = Service::Web.user();
    store(file, data.to_string().as_bytes())
        .and_then(|()| chown(file, Some(user), Some(user)))
        .or_fail(ErrorCode::Unavailable, WHAT)
}

/// One line for people.
pub fn describe(state: &State) -> String {
    state.address.as_deref().map_or_else(
        || "Web       only through a tunnel. To open it: qf address set <name>".to_owned(),
        |name| format!("Web       {}  {}", open_origin(name), sites::validity(name)),
    )
}

/// The same as data for the web interface.
pub fn data(state: &State) -> Value {
    state.address.as_deref().map_or(Value::Null, |name| {
        let automatic = load(name).is_ok_and(|stored| stored.automatic);
        json!({
            "name": name,
            "origin": open_origin(name),
            "daysLeft": proof::days_left(name).ok(),
            "automatic": automatic,
            "trouble": certificates::trouble(name).filter(|_| automatic),
        })
    })
}

/// Reads its name from an order.
pub fn name(text: &str) -> Result<String, Failure> {
    Site::name(text).map_err(|failure| {
        let text = "the address is a full name that leads to this server, such as \
                    qubefabric.example.org";
        Failure::new(failure.code(), text)
    })
}
