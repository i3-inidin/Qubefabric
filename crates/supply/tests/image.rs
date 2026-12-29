//! Signs small images, opens them and then damages them in many ways.
#![allow(clippy::unwrap_used)] // Helpers in this file are used by tests only.

mod sample;

use std::fs::{self, Permissions};
use std::io::Read;
use std::os::unix::fs::PermissionsExt;

use qf_crypto::SigningKey;
use qf_supply::{Image, Trust, sign};
use qf_types::ErrorCode;
use sample::{Sample, native, sample};

/// A signed image and a server that trusts the signer.
fn signed(test: &str) -> (Sample, Trust) {
    let sample = sample(test, native());
    let key = SigningKey::generate().unwrap();
    let approval = sign(&sample.folder, &key).unwrap();
    assert_eq!(*approval.digest(), sample.image);
    let trust = Trust::new(sample.folder.join("keys"));
    trust.add(&key.public().unwrap()).unwrap();
    (sample, trust)
}

fn refused(sample: &Sample, trust: &Trust) -> ErrorCode {
    let result = trust.approve(&sample.folder, &sample.image);
    result.unwrap_err().code()
}

#[test]
fn a_signed_image_opens_and_names_its_defaults() {
    let (sample, trust) = signed("intact");
    let approval = trust.approve(&sample.folder, &sample.image).unwrap();
    let image = Image::open(&sample.folder, &approval).unwrap();
    assert_eq!(image.defaults().command, ["/run", "-x"]);
    assert_eq!(image.defaults().stop_signal.as_deref(), Some("SIGQUIT"));
    let mut content = String::new();
    let mut layer = image.layers().next().unwrap().unwrap();
    layer.read_to_string(&mut content).unwrap();
    assert_eq!(content, "layer content");
}

#[test]
fn unsigned_and_strangely_signed_images_are_refused() {
    let sample = sample("unsigned", native());
    let trust = Trust::new(sample.folder.join("keys"));
    assert_eq!(refused(&sample, &trust), ErrorCode::MissingProof); // no key at all
    let ours = SigningKey::generate().unwrap().public().unwrap();
    trust.add(&ours).unwrap();
    assert_eq!(refused(&sample, &trust), ErrorCode::MissingProof); // no signature
    let stranger = SigningKey::generate().unwrap();
    sign(&sample.folder, &stranger).unwrap();
    assert_eq!(refused(&sample, &trust), ErrorCode::MissingProof); // not trusted
    let theirs = stranger.public().unwrap().fingerprint();
    let folder = sample
        .folder
        .join("qubefabric-signatures")
        .join(sample.image.hex());
    let copy = folder.join(format!("{}.sig", ours.fingerprint()));
    fs::rename(folder.join(format!("{theirs}.sig")), copy).unwrap();
    assert_eq!(refused(&sample, &trust), ErrorCode::Denied); // passed off as ours
}

#[test]
fn a_removed_key_no_longer_counts() {
    let (sample, trust) = signed("removed");
    let name = trust.keys().unwrap()[0].fingerprint();
    trust.remove(&name).unwrap();
    assert_eq!(refused(&sample, &trust), ErrorCode::MissingProof);
    assert!(trust.remove(&name).is_err());
}

#[test]
fn a_list_of_keys_that_others_can_change_is_not_used() {
    let (sample, trust) = signed("writable");
    let keys = sample.folder.join("keys");
    fs::set_permissions(&keys, Permissions::from_mode(0o777)).unwrap();
    assert_eq!(refused(&sample, &trust), ErrorCode::Denied);
}

#[test]
fn a_changed_document_is_denied_despite_the_signature() {
    let (sample, trust) = signed("document");
    let approval = trust.approve(&sample.folder, &sample.image).unwrap();
    let path = sample.blob(&sample.image);
    let changed = fs::read_to_string(&path).unwrap().replace(":13", ":14");
    fs::write(&path, changed).unwrap();
    let failure = Image::open(&sample.folder, &approval).unwrap_err();
    assert_eq!(failure.code(), ErrorCode::Denied);
}

#[test]
fn a_changed_layer_is_noticed_while_reading_and_never_signed() {
    let (sample, trust) = signed("layer");
    let approval = trust.approve(&sample.folder, &sample.image).unwrap();
    let image = Image::open(&sample.folder, &approval).unwrap();
    // Exchanged after opening: the check while reading still notices it.
    fs::write(sample.blob(&sample.layer), b"layer cOntent").unwrap();
    assert!(image.layers().next().unwrap().unwrap().finish().is_err());
    assert!(sign(&sample.folder, &SigningKey::generate().unwrap()).is_err());
}

#[test]
fn an_image_for_another_processor_is_not_signed() {
    let sample = sample("foreign", "s390x");
    let failure = sign(&sample.folder, &SigningKey::generate().unwrap()).unwrap_err();
    assert_eq!(failure.code(), ErrorCode::Invalid);
}
