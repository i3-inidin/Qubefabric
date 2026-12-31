//! Talks to the server and leads through an order.

use std::fs;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Duration;

use qf_crypto::{Purpose, SigningKey};
use qf_protocol::{
    Command, Greeting, Message, Order, Proof, Reply, SOCKET, exit, receive, request_content, send,
    sign_in_content,
};
use qf_types::{ErrorCode, Failure, OrFail};

use crate::session::{Saved, create, forget, ready, unlock};
use crate::terminal::{confirm, say, secret, warn};

/// Creates a personal key for signing in.
pub fn create_key(path: &Path) -> Result<u8, Failure> {
    let first = secret("New passphrase, at least 12 characters: ")?;
    if secret("The same again: ")? != first {
        let text = "the two passphrases differ, no key was created";
        return Err(Failure::new(ErrorCode::Invalid, text));
    }
    let key = SigningKey::generate()?;
    let public_path = path.with_extension("pub.pem");
    let what = "cannot create the key";
    create(path, 0o600, key.lock(&first)?.as_bytes()).or_fail(ErrorCode::Invalid, what)?;
    let public = key.public()?;
    create(&public_path, 0o644, &public.to_pem()?).or_fail(ErrorCode::Invalid, what)?;
    say(&format!(
        "created key {}\nkeep safe    {}\nfor server   {}",
        public.fingerprint(),
        path.display(),
        public_path.display()
    ))?;
    Ok(0)
}

/// Opens a session.
pub fn sign_in(account: &str, path: &Path) -> Result<u8, Failure> {
    let personal_key = fs::canonicalize(path).or_fail(ErrorCode::Invalid, "personal key")?;
    ready()?;
    let person = unlock(&personal_key)?;
    let key = SigningKey::generate()?;
    let session_key = key.public()?.as_raw().to_vec();
    let (stream, nonce) = connect()?;
    let content = sign_in_content(&nonce, account, &session_key);
    let message = Message::SignIn {
        account: account.to_owned(),
        signature: person.sign(Purpose::SignIn, &content)?,
        session_key,
    };
    send(&stream, &message)?;
    match receive(&stream, None)? {
        Reply::SignedIn { session, minutes } => {
            let session_key = String::from_utf8(key.to_pem()?);
            let session_key = session_key.or_fail(ErrorCode::Invalid, "session")?;
            let saved = Saved {
                session,
                session_key,
                personal_key,
            };
            saved.store()?;
            say(&format!(
                "signed in as {account} for {minutes} min at the latest\n\
                 You can look at everything. For changes, see: qf whoami"
            ))?;
            Ok(0)
        }
        reply => show(&reply),
    }
}

/// Ends the session here and on the server.
pub fn sign_out() -> Result<u8, Failure> {
    let reply = request(&Saved::load()?, &Command::SignOut);
    forget()?;
    show(&reply?)
}

/// Asks something that changes nothing about Cubes.
pub fn ask(command: &Command) -> Result<u8, Failure> {
    show(&request(&Saved::load()?, command)?)
}

/// Shows what an order would do, asks for a decision and carries it out.
pub fn change(order: Order) -> Result<u8, Failure> {
    let saved = Saved::load()?;
    let question = Command::Preview {
        order: order.clone(),
    };
    let preview = match request(&saved, &question)? {
        Reply::Preview(preview) => preview,
        reply => return show(&reply),
    };
    say(&format!("{}\nOrder     {}", preview.text, preview.name))?;
    if let Some(role) = &preview.missing_role {
        warn(&format!(
            "\nNothing was changed. This needs a role that is not active:\n  \
             qf role activate {role}"
        ));
        return Ok(exit::FAILED);
    }
    if !confirm("\nCarry this out? Type yes: ")? {
        warn("nothing was changed");
        return Ok(exit::FAILED);
    }
    let digest = preview.digest(&order);
    let proof = if preview.needs_proof {
        let key = saved.unlock()?;
        let signature = key.sign(Purpose::Confirmation, digest.as_bytes())?;
        Some(Proof::Key(signature))
    } else {
        None
    };
    let command = Command::Execute {
        preview: preview.name.clone(),
        order,
        digest: digest.to_string(),
        proof,
    };
    let reply = match request(&saved, &command) {
        Ok(reply) => reply,
        Err(failure) => {
            warn(&format!("{failure}, asking what became of the order"));
            find_out(&saved, &preview.name)?
        }
    };
    show(&reply)
}

/// Asks what became of an order whose answer was lost. The order itself is not
/// sent again.
fn find_out(saved: &Saved, order: &str) -> Result<Reply, Failure> {
    let hint = format!("It can be asked for at any time: qf order {order}");
    let question = Command::Order {
        order: order.to_owned(),
    };
    let mut attempts = 10;
    loop {
        match request(saved, &question) {
            Ok(Reply::Result {
                code: exit::RUNNING,
                ..
            }) => {}
            Ok(reply) => {
                // The service may have ended this session.
                warn(&hint);
                return Ok(reply);
            }
            Err(failure) if attempts == 0 => {
                let text = format!("{failure}\nIt is unclear what became of the order. {hint}");
                return Err(Failure::new(ErrorCode::UnknownOutcome, text));
            }
            Err(_) => attempts -= 1,
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

fn request(saved: &Saved, command: &Command) -> Result<Reply, Failure> {
    let key = SigningKey::from_pem(saved.session_key.as_bytes())?;
    let body = serde_json::to_string(command).or_fail(ErrorCode::Invalid, "request")?;
    let (stream, nonce) = connect()?;
    let content = request_content(&nonce, &saved.session, &body);
    let message = Message::Request {
        session: saved.session.clone(),
        signature: key.sign(Purpose::Request, &content)?,
        body,
    };
    send(&stream, &message)?;
    receive(&stream, None)
}

fn connect() -> Result<(UnixStream, String), Failure> {
    let stream = UnixStream::connect(SOCKET).or_fail(
        ErrorCode::Unavailable,
        "the server does not answer, is Qubefabric running?",
    )?;
    let greeting: Greeting = receive(&stream, Some(Duration::from_secs(10)))?;
    Ok((stream, greeting.nonce))
}

fn show(reply: &Reply) -> Result<u8, Failure> {
    match reply {
        Reply::Result { code: 0, text } => say(text).map(|()| 0),
        Reply::Result { code, text } => {
            warn(text);
            Ok(*code)
        }
        // A manifest made from an image. What it does not say goes elsewhere, so that
        // the manifest can be written to a file.
        Reply::Data { data } if data["manifest"].is_object() => {
            for note in data["notes"].as_array().into_iter().flatten() {
                warn(note.as_str().unwrap_or_default());
            }
            say(&format!("{:#}", data["manifest"])).map(|()| 0)
        }
        _ => {
            let text = "the server gave an unexpected answer";
            Err(Failure::new(ErrorCode::UnknownOutcome, text))
        }
    }
}
