//! Signs small images, opens them and then damages them in many ways.
#![allow(clippy::unwrap_used)] // Helpers in this file are used by tests only.

mod sample;

use std::fs;
use std::io::Read;
use std::path::Path;

use qf_crypto::SigningKey;
use qf_supply::{Approval, Image, Trust, Weaknesses, inspect};
use qf_types::{ErrorCode, Failure};
use sample::{Sample, native, sample};

/// Accepts an image without asking anybody.
fn sign(folder: &Path, key: &SigningKey) -> Result<Approval, Failure> {
    let image = inspect(folder)?;
    let reason = "a test".to_owned();
    let acceptance = image.accept("a test", Weaknesses::NotChecked { reason })?;
    image.sign(acceptance, key)
}

/// A signed image and a server that trusts the signer.
fn signed(test: &str) -> (Sample, Trust) {
    let sample = sample(test, native());
    let key = SigningKey::generate().unwrap();
    let approval = sign(&sample.folder, &key).unwrap();
    assert_eq!(*approval.digest(), sample.image);
    let trust = Trust::new(vec![key.public().unwrap()]);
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
    let mut content = Vec::new();
    let mut layer = image.layers().next().unwrap().unwrap();
    layer.read_to_end(&mut content).unwrap();
    assert_eq!(content, fs::read(sample.blob(&sample.layer)).unwrap());
    let shown = approval.acceptance().to_string();
    assert!(shown.contains("Debian 13, 1 packages") && shown.contains("NOT CHECKED"));
}

#[test]
fn unsigned_and_strangely_signed_images_are_refused() {
    let sample = sample("unsigned", native());
    let nobody = Trust::new(Vec::new());
    assert_eq!(refused(&sample, &nobody), ErrorCode::MissingProof); // no key at all
    let ours = SigningKey::generate().unwrap().public().unwrap();
    let trust = Trust::new(vec![ours.clone()]);
    assert_eq!(refused(&sample, &trust), ErrorCode::MissingProof); // no signature
    let stranger = SigningKey::generate().unwrap();
    sign(&sample.folder, &stranger).unwrap();
    assert_eq!(refused(&sample, &trust), ErrorCode::MissingProof); // not trusted
    let theirs = stranger.public().unwrap().fingerprint();
    let folder = sample
        .folder
        .join("qubefabric-signatures")
        .join(sample.image.hex());
    for kind in ["sig", "json"] {
        let copy = folder.join(format!("{}.{kind}", ours.fingerprint()));
        fs::rename(folder.join(format!("{theirs}.{kind}")), copy).unwrap();
    }
    assert_eq!(refused(&sample, &trust), ErrorCode::Denied); // passed off as ours
}

#[test]
fn a_changed_document_is_denied_despite_the_signature() {
    let (sample, trust) = signed("document");
    let approval = trust.approve(&sample.folder, &sample.image).unwrap();
    let path = sample.blob(&sample.image);
    let changed = fs::read_to_string(&path)
        .unwrap()
        .replace("\"schemaVersion\":2", "\"schemaVersion\":3");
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
    let path = sample.blob(&sample.layer);
    let mut content = fs::read(&path).unwrap();
    let place = content.len() / 2;
    content[place] ^= 1;
    fs::write(path, content).unwrap();
    assert!(image.layers().next().unwrap().unwrap().finish().is_err());
    assert!(sign(&sample.folder, &SigningKey::generate().unwrap()).is_err());
}

#[test]
fn an_image_for_another_processor_is_not_signed() {
    let sample = sample("foreign", "s390x");
    let failure = sign(&sample.folder, &SigningKey::generate().unwrap()).unwrap_err();
    assert_eq!(failure.code(), ErrorCode::Invalid);
}

#[test]
fn an_acceptance_needs_a_source_and_its_component_list() {
    let (sample, trust) = signed("acceptance");
    let image = inspect(&sample.folder).unwrap();
    for source in ["", "two\nlines"] {
        let reason = "a test".to_owned();
        assert!(
            image
                .accept(source, Weaknesses::NotChecked { reason })
                .is_err()
        );
    }
    let folder = sample
        .folder
        .join("qubefabric-signatures")
        .join(sample.image.hex());
    let list = folder.join("components.cdx.json");
    let text = fs::read_to_string(&list).unwrap();
    assert!(text.contains("pkg:deb/debian/bash@5.2-1?distro=debian-13"));
    fs::write(&list, text.replace("5.2-1", "5.2-2")).unwrap();
    assert_eq!(refused(&sample, &trust), ErrorCode::MissingProof);
    fs::remove_file(&list).unwrap();
    assert_eq!(refused(&sample, &trust), ErrorCode::MissingProof);
}

#[test]
fn a_changed_acceptance_is_denied() {
    let (sample, trust) = signed("rewritten");
    let folder = sample
        .folder
        .join("qubefabric-signatures")
        .join(sample.image.hex());
    let document = folder.join(format!("{}.json", trust.keys()[0].fingerprint()));
    let text = fs::read_to_string(&document).unwrap();
    fs::write(&document, text.replace("a test", "the maker")).unwrap();
    assert_eq!(refused(&sample, &trust), ErrorCode::Denied);
}
