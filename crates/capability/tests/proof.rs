//! Tries to use proofs that belong to somebody or something else.
#![allow(clippy::unwrap_used)] // Helpers here are used by tests only.

use std::path::PathBuf;

use qf_capability::{Connection, Grant, LIFETIME, Pass};
use qf_crypto::{PublicKey, SigningKey, digest};
use qf_identity::{Binding, Domain, Identity, Issuer, Request};
use qf_types::{ErrorCode, Generation, Id};

const NOW: u64 = 1000;

struct Run {
    identity: Identity,
    key: SigningKey,
    endpoint: PublicKey,
}

struct Server {
    folder: PathBuf,
    issuer: Issuer,
    authority: SigningKey,
    domain: Domain,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

impl Server {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("qf-proof-{name}-{}", std::process::id()));
        let issuer = Issuer::open(&folder).unwrap();
        Self {
            folder,
            issuer,
            authority: SigningKey::generate().unwrap(),
            domain: Domain {
                host: name.to_owned(),
                epoch: 1,
                boot: "boot".to_owned(),
            },
        }
    }

    fn run(&self, service: &str) -> Run {
        let key = SigningKey::generate().unwrap();
        let binding = Binding {
            domain: self.domain.clone(),
            service: Id::parse(service).unwrap(),
            instance: format!("run of {service}"),
            generation: Generation::new(1),
            image: digest(b"image"),
        };
        let request = Request::new(binding, &key).unwrap();
        Run {
            identity: self.issuer.issue(request, &self.domain).unwrap(),
            key,
            endpoint: SigningKey::generate().unwrap().public().unwrap(),
        }
    }

    fn grant(&self, rule: &Connection, run: &Run) -> Grant {
        let identity = run.identity.digest().to_string();
        Grant::sign(rule, &identity, 1, NOW, &self.authority).unwrap()
    }
}

impl Run {
    fn pass(&self) -> Pass {
        Pass::new(&self.identity, &self.key, &self.endpoint, NOW).unwrap()
    }
}

fn rule(from: &str, to: &str, port: &str) -> Connection {
    Connection::parse(from, to, port).unwrap()
}

#[test]
fn a_grant_fits_one_run_and_one_rule_for_a_few_minutes() {
    let server = Server::new("grant");
    let (app, other) = (server.run("app"), server.run("other"));
    let wanted = rule("app", "db", "5432");
    let grant = server.grant(&wanted, &app);
    let authority = server.authority.public().unwrap();
    let check = |rule: &Connection, run: &Run, now| {
        grant
            .check(rule, &run.identity, &authority, now)
            .map_err(|failure| failure.code())
    };
    assert_eq!(check(&wanted, &app, NOW), Ok(()));
    assert_eq!(check(&wanted, &app, NOW + LIFETIME - 1), Ok(()));
    assert_eq!(check(&wanted, &app, NOW + LIFETIME), Err(ErrorCode::Stale));
    assert_eq!(check(&wanted, &app, NOW - 1), Err(ErrorCode::Stale));
    // The third Cube has copied the grant of the application.
    assert_eq!(check(&wanted, &other, NOW), Err(ErrorCode::Denied));
    for (from, to, port) in [
        ("other", "db", "5432"),
        ("db", "app", "5432"),
        ("app", "db", "5433"),
        ("app", "web", "5432"),
    ] {
        let result = check(&rule(from, to, port), &app, NOW);
        assert_eq!(result, Err(ErrorCode::Denied), "{from} {to} {port}");
    }
}

#[test]
fn a_grant_from_a_stranger_or_with_a_changed_time_is_refused() {
    let server = Server::new("stranger");
    let app = server.run("app");
    let wanted = rule("app", "db", "5432");
    let grant = server.grant(&wanted, &app);
    let stranger = SigningKey::generate().unwrap().public().unwrap();
    assert!(grant.check(&wanted, &app.identity, &stranger, NOW).is_err());

    let text = serde_json::to_string(&grant).unwrap();
    let longer = text.replace("\"until\":1300", "\"until\":9300");
    assert_ne!(text, longer);
    let longer: Grant = serde_json::from_str(&longer).unwrap();
    let authority = server.authority.public().unwrap();
    assert!(
        longer
            .check(&wanted, &app.identity, &authority, NOW)
            .is_err()
    );
}

#[test]
fn a_pass_fits_only_the_channel_of_its_own_endpoint() {
    let server = Server::new("pass");
    let (app, other) = (server.run("app"), server.run("other"));
    let issuer = server.issuer.public();
    let pass = app.pass();
    let check = |pass: &Pass, proven: &PublicKey, now| {
        pass.check(proven, issuer, &server.domain, now)
            .map(|identity| identity.binding().service.to_string())
            .map_err(|failure| failure.code())
    };
    assert_eq!(check(&pass, &app.endpoint, NOW), Ok("app".to_owned()));
    // Somebody else shows the pass over their own channel.
    assert_eq!(check(&pass, &other.endpoint, NOW), Err(ErrorCode::Denied));
    let late = check(&pass, &app.endpoint, NOW + LIFETIME);
    assert_eq!(late, Err(ErrorCode::Stale));
    // Somebody else vouches for their own key with the identity of the app.
    let forged = Pass::new(&app.identity, &other.key, &other.endpoint, NOW).unwrap();
    assert_eq!(check(&forged, &other.endpoint, NOW), Err(ErrorCode::Denied));
}

#[test]
fn an_identity_from_another_server_or_epoch_is_refused() {
    let (here, there) = (Server::new("here"), Server::new("there"));
    let app = there.run("app");
    let pass = app.pass();
    let foreign = pass.check(&app.endpoint, here.issuer.public(), &here.domain, NOW);
    assert!(foreign.is_err());
    let later = Domain {
        epoch: 2,
        ..there.domain.clone()
    };
    let later = pass.check(&app.endpoint, there.issuer.public(), &later, NOW);
    assert_eq!(later.unwrap_err().code(), ErrorCode::Denied);
}
