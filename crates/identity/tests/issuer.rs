//! Issues identities and then tries to obtain them by false pretences.
#![allow(clippy::unwrap_used)] // Helpers in this file are used by tests only.

use std::fs;
use std::path::PathBuf;

use qf_crypto::SigningKey;
use qf_identity::{Binding, Identity, Issuer, Request};
use qf_types::{Digest, ErrorCode, Failure, Generation, Id};

struct Folder(PathBuf);

impl Folder {
    fn new(test: &str) -> Self {
        let name = format!("qf-identity-{test}-{}", std::process::id());
        Self(std::env::temp_dir().join(name))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run(generation: u64) -> Binding {
    Binding {
        cube: Id::parse("web").unwrap(),
        generation: Generation::new(generation),
        image: Digest::from_sha256([7; 32]),
        boot: "first boot".to_owned(),
    }
}

fn ask(issuer: &Issuer, binding: Binding) -> Result<Identity, Failure> {
    issuer.issue(Request::new(binding, &SigningKey::generate()?)?)
}

#[test]
fn an_identity_fits_only_its_own_run() {
    let folder = Folder::new("run");
    let issuer = Issuer::open(&folder.0).unwrap();
    let identity = ask(&issuer, run(1)).unwrap();
    assert!(identity.is_for(&run(1), issuer.public()));
    assert!(!identity.is_for(&run(2), issuer.public()));
    for change in [
        |binding: &mut Binding| binding.cube = Id::parse("other").unwrap(),
        |binding: &mut Binding| binding.image = Digest::from_sha256([8; 32]),
        |binding: &mut Binding| binding.boot = "second boot".to_owned(),
    ] {
        let mut other = run(1);
        change(&mut other);
        assert!(!identity.is_for(&other, issuer.public()));
    }
    let stranger = SigningKey::generate().unwrap().public().unwrap();
    assert!(!identity.is_for(&run(1), &stranger));
}

#[test]
fn every_run_gets_one_identity_with_a_new_key() {
    let folder = Folder::new("once");
    let issuer = Issuer::open(&folder.0).unwrap();
    let first = ask(&issuer, run(1)).unwrap();
    let again = ask(&issuer, run(1)).unwrap_err();
    assert_eq!(again.code(), ErrorCode::Conflict);
    let second = ask(&issuer, run(2)).unwrap();
    assert_ne!(first.key().fingerprint(), second.key().fingerprint());
    assert!(ask(&issuer, run(1)).is_err());
}

#[test]
fn the_issuer_remembers_across_a_restart() {
    let folder = Folder::new("restart");
    let before = Issuer::open(&folder.0).unwrap();
    ask(&before, run(5)).unwrap();
    let after = Issuer::open(&folder.0).unwrap();
    assert_eq!(before.public().fingerprint(), after.public().fingerprint());
    assert!(ask(&after, run(5)).is_err());
    ask(&after, run(6)).unwrap();
}

#[test]
fn a_changed_memory_stops_the_issuer() {
    let folder = Folder::new("memory");
    let issuer = Issuer::open(&folder.0).unwrap();
    ask(&issuer, run(5)).unwrap();
    let file = folder.0.join("web.json");
    let text = fs::read_to_string(&file).unwrap();
    fs::write(&file, text.replace("\"generation\":5", "\"generation\":1")).unwrap();
    let failure = ask(&issuer, run(2)).unwrap_err();
    assert_eq!(failure.code(), ErrorCode::UnknownOutcome);
}

#[test]
fn a_damaged_key_is_not_replaced() {
    let folder = Folder::new("key");
    drop(Issuer::open(&folder.0).unwrap());
    fs::write(folder.0.join("key.pem"), "damaged").unwrap();
    assert!(Issuer::open(&folder.0).is_err());
    assert_eq!(fs::read(folder.0.join("key.pem")).unwrap(), b"damaged");
}
