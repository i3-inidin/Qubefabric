//! Resets the state of a server and interrupts changes.
#![allow(clippy::unwrap_used)] // Helpers here are used by tests only.

use std::fs;
use std::num::NonZeroU16;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use qf_capability::{Connection, Entry, Exit, Port, Site, Target};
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
        key: Some(key),
        roles: vec![ADMINISTERING.to_owned()],
        passkeys: Vec::new(),
            external: None,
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
            key: SigningKey::generate().unwrap().public().ok(),
            roles,
            passkeys: Vec::new(),
            external: None,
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
    let hold = |name: &str, roles: &[&str]| {
        let roles = roles.iter().map(|&role| role.to_owned()).collect();
        Change::SetRoles(name.to_owned(), roles)
    };
    authority.change(hold("kim", &["operation"])).unwrap();
    assert!(authority.change(remove("admin")).is_err());
    assert!(authority.change(hold("admin", &["logs"])).is_err());
    assert!(authority.change(hold("nobody", &["logs"])).is_err());
    authority.change(hold("kim", &[ADMINISTERING])).unwrap();
    let key = SigningKey::generate().unwrap().public().unwrap();
    let pem = String::from_utf8(key.to_pem().unwrap()).unwrap();
    let replace = || Change::ReplaceKey("kim".to_owned(), pem.clone());
    let state = authority.change(replace()).unwrap();
    let kim = Account::from_record(&state.accounts[1], None).unwrap();
    assert_eq!(kim.key.unwrap().fingerprint(), key.fingerprint());
    assert!(authority.change(replace()).is_err());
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

#[test]
fn the_address_of_the_web_interface_ends_with_a_new_beginning() {
    let server = Server::new("address");
    let mut authority = server.authority();
    authority.change(start_over("admin")).unwrap();
    let set = |name: &str| Change::SetAddress(Some(name.to_owned()));
    let state = authority.change(set("qf.example.org")).unwrap();
    assert_eq!(state.address.as_deref(), Some("qf.example.org"));
    assert!(
        authority
            .change(Change::SetAddress(None))
            .unwrap()
            .address
            .is_none()
    );
    authority.change(set("qf.example.org")).unwrap();
    let state = authority.change(start_over("kim")).unwrap();
    assert!(state.address.is_none());
}

#[test]
fn only_the_gateway_learns_the_way_to_the_internet() {
    let server = Server::new("internet");
    let mut authority = server.authority();
    authority.change(start_over("admin")).unwrap();
    let (app, web) = (Id::parse("app").unwrap(), Id::parse("web").unwrap());
    let exit = |target: &str| Exit {
        from: app.clone(),
        to: Target::parse(target).unwrap(),
    };
    for target in ["example.org:443", "192.0.2.1"] {
        authority.change(Change::AllowExit(exit(target))).unwrap();
    }
    let site = Site::parse("www.example.org", "web", "8080").unwrap();
    authority.change(Change::AddSite(site.clone())).unwrap();

    // Two targets, but only one way there.
    let sheet = authority.sheet(&app, "run").unwrap();
    assert_eq!(sheet.outgoing.len(), 1);
    assert_eq!(
        sheet.outgoing[0].connection,
        Connection::outward(app.clone(), false)
    );
    assert!(sheet.exits.is_empty() && sheet.entries.is_empty());
    let gateway = authority.sheet(&Id::internet(), "run").unwrap();
    assert_eq!((gateway.exits.len(), gateway.entries.len()), (2, 2));
    assert_eq!(gateway.incoming, [Connection::outward(app.clone(), false)]);
    assert_eq!(gateway.outgoing.len(), 2);
    let ingress = authority.sheet(&Id::ingress(), "run").unwrap();
    assert_eq!(ingress.outgoing[0].connection, site.inward());
    assert_eq!(
        authority.sheet(&web, "run").unwrap().incoming,
        [site.inward()]
    );

    // The ports of the websites are taken as long as there is one.
    let number = NonZeroU16::new(443).unwrap();
    let port = Port::tcp(number);
    let entry = Entry {
        port,
        cube: web,
        at: number,
        proxy_protocol: false,
    };
    let taken = authority.change(Change::Open(entry.clone()));
    assert_eq!(taken.unwrap_err().code(), ErrorCode::Conflict);
    assert!(authority.change(Change::Close(port)).is_err());
    assert!(authority.change(Change::AddSite(site.clone())).is_err());
    authority.change(Change::RemoveSite(site.name)).unwrap();
    authority.change(Change::Open(entry.clone())).unwrap();
    assert!(authority.change(Change::Open(entry)).is_err());
    authority.change(Change::Close(port)).unwrap();

    let last = exit("192.0.2.1");
    authority
        .change(Change::WithdrawExit(last.clone()))
        .unwrap();
    assert!(authority.change(Change::WithdrawExit(last)).is_err());
    let gateway = authority.sheet(&Id::internet(), "run").unwrap();
    assert_eq!((gateway.exits.len(), gateway.entries.len()), (1, 0));
}
