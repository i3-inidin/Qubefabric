//! Asks the identity service.

use qf_crypto::bytes::{form, form_text};
use qf_curl::{Proof, Request, USUAL_PATIENCE, send};
use qf_login::{Person, Service};
use qf_protocol::Voucher;
use qf_service::ALERTS;
use qf_types::{ErrorCode, Failure, OrFail, now};
use serde_json::Value;

use crate::alerts::Folder;

const WHAT: &str = "the identity service";
/// Largest accepted answer. Somebody can belong to many groups.
const LIMIT: u64 = 1024 * 1024;
const FORM: &str = "application/x-www-form-urlencoded";

/// What a service says about itself.
pub struct About {
    pub authorize: String,
    pub token: String,
    pub basic: bool,
}

/// Asks a service for its description.
pub fn discover(issuer: &str, authority: &str) -> Result<About, Failure> {
    let address = format!(
        "{}/.well-known/openid-configuration",
        issuer.trim_end_matches('/')
    );
    let (status, answer) = ask(&address, authority, Proof::None, None)?;
    if status != 200 {
        let text = format!("there is no identity service at {address}, status {status}");
        return Err(Failure::new(ErrorCode::Invalid, text));
    }
    let text = |name: &str| answer[name].as_str().unwrap_or_default();
    if text("issuer") != issuer {
        let text = format!(
            "this service calls itself {:?}. Please give exactly this address",
            text("issuer")
        );
        return Err(Failure::new(ErrorCode::Invalid, text));
    }
    let (authorize, token) = (text("authorization_endpoint"), text("token_endpoint"));
    if !is_address(authorize) || !is_address(token) {
        let text = "this service does not say where people sign in over a protected connection";
        return Err(Failure::new(ErrorCode::Invalid, text));
    }
    // Most name what they can do. What is not named is found out.
    let can = |name: &str, wanted: &str| {
        let all = answer[name].as_array();
        all.is_none_or(|all| all.iter().any(|one| one == wanted))
    };
    if !can("response_types_supported", "code") || !can("code_challenge_methods_supported", "S256")
    {
        let text = "this service cannot give a code that only the browser that asked can use \
                    (PKCE with S256)";
        return Err(Failure::new(ErrorCode::Invalid, text));
    }
    Ok(About {
        authorize: authorize.to_owned(),
        token: token.to_owned(),
        basic: answer["token_endpoint_auth_methods_supported"]
            .as_array()
            .is_some_and(|all| all.iter().all(|one| one != "client_secret_post")),
    })
}

/// Whether this is a complete address of a protected place.
pub fn is_address(text: &str) -> bool {
    let rest = text.strip_prefix("https://").unwrap_or_default();
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let plain = text.bytes().all(|byte| byte.is_ascii_graphic());
    plain && text.len() <= 2000 && !host.is_empty() && !host.contains('@')
}

/// Exchanges the code of a browser for what the service says about the person.
pub fn exchange(
    service: &Service,
    secret: &str,
    voucher: &Voucher,
    nonce: &str,
    confirmation: bool,
) -> Result<Person, Failure> {
    let place = redirect(&voucher.origin);
    let mut fields = vec![
        ("grant_type", "authorization_code"),
        ("code", voucher.code.as_str()),
        ("redirect_uri", place.as_str()),
        ("code_verifier", voucher.verifier.as_str()),
    ];
    let encoded = (form_text(&service.client), form_text(secret));
    let proof = if service.basic && !secret.is_empty() {
        Proof::Account(&encoded.0, &encoded.1)
    } else {
        fields.push(("client_id", service.client.as_str()));
        if !secret.is_empty() {
            fields.push(("client_secret", secret));
        }
        Proof::None
    };
    let body = form(&fields);
    let (status, answer) = ask(&service.token, &service.authority, proof, Some(&body))?;
    let text = |name: &str| answer[name].as_str().unwrap_or_default();
    if status != 200 {
        let reason = [text("error"), text("error_description")].join(" ");
        let reason: String = reason
            .chars()
            .filter(|c| !c.is_control())
            .take(300)
            .collect();
        let text = format!(
            "the identity service refuses this, status {status}: {}",
            reason.trim()
        );
        return Err(Failure::new(ErrorCode::Denied, text));
    }
    service.read(text("id_token"), nonce, now(), confirmation)
}

/// Where the service sends the browser back to.
pub fn redirect(origin: &str) -> String {
    format!("{origin}/external")
}

fn ask(
    address: &str,
    authority: &str,
    proof: Proof<'_>,
    body: Option<&str>,
) -> Result<(u16, Value), Failure> {
    let folder = Folder::create()?;
    let authority = if authority.is_empty() {
        None
    } else {
        Some(folder.file("authority.pem", authority)?)
    };
    let body = body.map(|body| folder.file("message", body)).transpose()?;
    let to = folder.place("answer");
    let status = send(
        &Request {
            address,
            proof,
            accept: "application/json",
            to: &to,
            limit: LIMIT,
            send: body.as_deref().map(|body| (body, FORM)),
            authority: authority.as_deref(),
            user: Some(ALERTS),
            patience: USUAL_PATIENCE,
        },
        |_| {},
    );
    let status = status.map_err(|failure| {
        let text = format!("{WHAT} does not answer: {}", failure);
        Failure::new(ErrorCode::Unavailable, text)
    })?;
    let answer = std::fs::read(&to).or_fail(ErrorCode::Unavailable, WHAT)?;
    Ok((status, serde_json::from_slice(&answer).unwrap_or_default()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_protected_places_are_asked() {
        for right in ["https://id.example.org", "https://a:8443/realms/one"] {
            assert!(is_address(right), "{right}");
        }
        for wrong in [
            "",
            "https://",
            "http://id.example.org",
            "https:///a",
            "https://a@b",
            "https://a b",
            "https://a\n",
        ] {
            assert!(!is_address(wrong), "{wrong}");
        }
    }
}
