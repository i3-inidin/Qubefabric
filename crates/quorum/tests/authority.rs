//! Resets the state of a server and interrupts changes.
#![allow(clippy::unwrap_used)] // Helpers here are used by tests only.

use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use qf_capability::Connection;
use qf_crypto::SigningKey;
use qf_login::{ADMINISTERING, Account, AccountRecord};
use qf_quorum::{Authority, Change, Counter, Standing};
use qf_types::{ErrorCode, Failure, Id};

/// A chip whose value outlives the authority.
#[derive(Clone, Default)]
struct Chip {
    value: Arc<Mutex<u64>>,
    broken: Arc<Mutex<bool>>,
}

impl Counter for Chip {
    fn value(&mut self) -> Result<u64, Failure> {
        Ok(*self.value.lock().unwrap())
    }

    fn increment(&mut self) -> Result<u64, Failure> {
        if *self.broken.lock().unwrap() {
            return Err(Failure::new(ErrorCode::Unavailable, "power failure"));
        }
        *self.value.lock().unwrap() += 1;
        self.value()
    }
}

struct Server {
    folder: PathBuf,
    chip: Chip,
}

impl Server {
    fn new(test: &str) -> Self {
        let name = format!("qf-quorum-{test}-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir_all(&folder).unwrap();
        let chip = Chip::default();
        *chip.value.lock().unwrap() = 40; // used before
        Self { folder, chip }
    }

    /// As after a restart of the service.
    fn authority(&self) -> Authority {
        Authority::new(&self.folder, Some(Box::new(self.chip.clone())))
    }

    fn file(&self) -> PathBuf {
        self.folder.join("state.json")
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

fn start_over(name: &str) -> Change {
    let key = SigningKey::generate().unwrap().public().unwrap();
    let name = Id::parse(name).unwrap();
    Change::StartOver(record(Account {
        name,
        key,
        roles: vec![ADMINISTERING.to_owned()],
        passkeys: Vec::new(),
    }))
}

fn record(account: Account) -> AccountRecord {
    account.to_record().unwrap()
}

fn key() -> (String, String) {
    let key = SigningKey::generate().unwrap().public().unwrap();
    let pem = String::from_utf8(key.to_pem().unwrap()).unwrap();
    (key.fingerprint().to_string(), pem)
}

#[test]
fn somebody_can_always_decide_about_accounts() {
    let server = Server::new("accounts");
    let mut authority = server.authority();
    authority.change(start_over("admin")).unwrap();
    let other = |roles: Vec<String>| {
        Change::AddAccount(record(Account {
            name: Id::parse("kim").unwrap(),
            key: SigningKey::generate().unwrap().public().unwrap(),
            roles,
            passkeys: Vec::new(),
        }))
    };
    let remove = |name: &str| Change::RemoveAccount(name.to_owned());
    authority.change(other(Vec::new())).unwrap();
    assert!(authority.change(other(Vec::new())).is_err());
    assert!(authority.change(remove("admin")).is_err());
    authority.change(remove("kim")).unwrap();
    assert!(authority.change(remove("kim")).is_err());
    authority
        .change(other(vec![ADMINISTERING.to_owned()]))
        .unwrap();
    assert_eq!(authority.change(remove("admin")).unwrap().accounts.len(), 1);
}

#[test]
fn a_change_survives_a_restart() {
    let server = Server::new("restart");
    let (name, pem) = key();
    let mut authority = server.authority();
    assert!(authority.state().unwrap().accounts.is_empty());
    authority.change(start_over("admin")).unwrap();
    authority.change(Change::TrustKey(pem.clone())).unwrap();
    assert!(authority.change(Change::TrustKey(pem.clone())).is_err());
    let mut authority = server.authority();
    let state = authority.state().unwrap();
    assert!(state.protected);
    assert_eq!((state.accounts.len(), &state.image_keys[0]), (1, &pem));
    authority.change(Change::DistrustKey(name.clone())).unwrap();
    assert!(authority.change(Change::DistrustKey(name)).is_err());
    assert!(server.authority().state().unwrap().image_keys.is_empty());
}

#[test]
fn an_older_state_is_not_used_any_more() {
    let server = Server::new("reset");
    let (name, pem) = key();
    let mut authority = server.authority();
    authority.change(start_over("admin")).unwrap();
    authority.change(Change::TrustKey(pem.clone())).unwrap();
    let backup = fs::read(server.file()).unwrap();
    authority.change(Change::DistrustKey(name)).unwrap();
    fs::write(server.file(), backup).unwrap();
    let mut authority = server.authority();
    assert_eq!(authority.state().unwrap_err().code(), ErrorCode::Stale);
    assert!(authority.change(Change::TrustKey(pem)).is_err());
    // Only starting over helps, and it brings nothing old back.
    let state = authority.change(start_over("other")).unwrap();
    assert!(state.protected && state.image_keys.is_empty());
    assert!(server.authority().state().is_ok());
}

#[test]
fn a_deleted_state_lets_nobody_in() {
    let server = Server::new("deleted");
    server.authority().change(start_over("admin")).unwrap();
    fs::remove_file(server.file()).unwrap();
    assert!(server.authority().state().unwrap().accounts.is_empty());
}

#[test]
fn an_interrupted_change_is_completed() {
    let server = Server::new("interrupted");
    let mut authority = server.authority();
    authority.change(start_over("admin")).unwrap();
    *server.chip.broken.lock().unwrap() = true;
    let failure = authority.change(Change::TrustKey(key().1)).unwrap_err();
    assert_eq!(failure.code(), ErrorCode::UnknownOutcome);
    assert!(authority.state().is_err());
    *server.chip.broken.lock().unwrap() = false;
    assert_eq!(server.authority().state().unwrap().image_keys.len(), 1);
    assert_eq!(*server.chip.value.lock().unwrap(), 42);
}

#[test]
fn a_protected_state_is_not_used_without_its_chip() {
    let server = Server::new("chip");
    server.authority().change(start_over("admin")).unwrap();
    let mut without = Authority::new(&server.folder, None);
    assert_eq!(without.state().unwrap_err().code(), ErrorCode::Stale);
    // The other way round the state says honestly that it is not protected.
    without.change(start_over("admin")).unwrap();
    assert!(!server.authority().state().unwrap().protected);
}

#[test]
fn every_beginning_is_a_new_epoch_and_a_lost_state_a_new_server() {
    let server = Server::new("epoch");
    let mut authority = server.authority();
    assert_eq!(
        authority.standing().unwrap_err().code(),
        ErrorCode::Denied,
        "without an administrator nothing is confirmed"
    );
    authority.change(start_over("admin")).unwrap();
    let first = authority.standing().unwrap();
    first.check().unwrap();
    assert_eq!(first.epoch, 1);
    authority.change(Change::TrustKey(key().1)).unwrap();
    let second = authority.standing().unwrap();
    assert_eq!((&second.host, second.epoch), (&first.host, 1));
    assert!(second.revision > first.revision && second.state != first.state);
    let backup = fs::read(server.file()).unwrap();
    authority.change(start_over("admin")).unwrap();
    let third = authority.standing().unwrap();
    assert_eq!((&third.host, third.epoch), (&first.host, 2));
    // Even a running service notices that its file was exchanged.
    fs::write(server.file(), backup).unwrap();
    assert_eq!(authority.standing().unwrap_err().code(), ErrorCode::Stale);
    authority.change(start_over("admin")).unwrap();
    let fourth = authority.standing().unwrap();
    assert!(fourth.host != first.host && fourth.key != first.key);
}

#[test]
fn a_changed_confirmation_is_worthless() {
    let server = Server::new("standing");
    let mut authority = server.authority();
    authority.change(start_over("admin")).unwrap();
    let genuine = authority.standing().unwrap();
    for change in [
        |standing: &mut Standing| standing.epoch += 1,
        |standing: &mut Standing| standing.revision += 1,
        |standing: &mut Standing| standing.until += 1000,
        |standing: &mut Standing| standing.host.push('x'),
    ] {
        let mut changed = genuine.clone();
        change(&mut changed);
        assert_eq!(changed.check().unwrap_err().code(), ErrorCode::Denied);
    }
}

#[test]
fn a_connection_counts_from_its_permission_to_its_withdrawal() {
    let server = Server::new("connections");
    let mut authority = server.authority();
    let rule = Connection::parse("app", "db", "5432").unwrap();
    let (app, db) = (Id::parse("app").unwrap(), Id::parse("db").unwrap());
    assert!(authority.sheet(&app, "run").is_err());
    authority.change(start_over("admin")).unwrap();
    assert!(authority.sheet(&app, "run").unwrap().outgoing.is_empty());

    authority.change(Change::Allow(rule.clone())).unwrap();
    let again = authority.change(Change::Allow(rule.clone()));
    assert_eq!(again.unwrap_err().code(), ErrorCode::Conflict);
    let sheet = authority.sheet(&app, "run").unwrap();
    assert_eq!(sheet.outgoing[0].connection, rule);
    assert!(sheet.incoming.is_empty());
    let sheet = authority.sheet(&db, "run").unwrap();
    assert!(sheet.outgoing.is_empty());
    assert_eq!(sheet.incoming, std::slice::from_ref(&rule));

    let backup = fs::read(server.file()).unwrap();
    authority.change(Change::Withdraw(rule.clone())).unwrap();
    assert!(authority.sheet(&app, "run").unwrap().outgoing.is_empty());
    assert!(authority.change(Change::Withdraw(rule.clone())).is_err());
    // A backup does not bring the withdrawn permission back.
    fs::write(server.file(), backup).unwrap();
    let old = authority.sheet(&app, "run");
    assert_eq!(old.unwrap_err().code(), ErrorCode::Stale);
    authority.change(start_over("admin")).unwrap();
    assert!(authority.state().unwrap().connections.is_empty());
}
