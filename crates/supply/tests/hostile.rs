//! Images that somebody has built to deceive or harm the operator.
#![allow(clippy::unwrap_used)] // Helpers in this file are used by tests only.

mod sample;

use std::fs;
use std::os::unix::fs::symlink;

use qf_crypto::SigningKey;
use qf_supply::{Trust, Weakness, Weaknesses, inspect};
use qf_types::is_visible;
use sample::{Sample, native, sample, sample_with};

fn sign(sample: &Sample) -> Result<Trust, qf_types::Failure> {
    let key = SigningKey::generate().unwrap();
    let image = inspect(&sample.folder)?;
    let reason = "a test".to_owned();
    let acceptance = image.accept("a test", Weaknesses::NotChecked { reason })?;
    image.sign(acceptance, &key)?;
    Ok(Trust::new(vec![key.public()?]))
}

#[test]
fn a_link_in_the_image_folder_does_not_lead_to_foreign_files() {
    let sample = sample("link", native());
    let precious = sample.folder.join("precious");
    fs::write(&precious, "a key").unwrap();
    let all = sample.folder.join("qubefabric-signatures");
    let folder = all.join(sample.image.hex());
    fs::create_dir_all(&folder).unwrap();
    symlink(&precious, folder.join("components.cdx.json")).unwrap();
    let trust = sign(&sample).unwrap();
    assert_eq!(fs::read_to_string(&precious).unwrap(), "a key");
    assert!(trust.approve(&sample.folder, &sample.image).is_ok());

    // The folders themselves could be links as well.
    let elsewhere = sample.folder.join("elsewhere");
    fs::create_dir_all(elsewhere.join(sample.image.hex())).unwrap();
    for link in [&folder, &all] {
        fs::remove_dir_all(link).unwrap();
        symlink(&elsewhere, link).unwrap();
        assert!(sign(&sample).is_err());
        fs::remove_file(link).unwrap();
        fs::create_dir(link).unwrap();
    }
    let inside = elsewhere.join(sample.image.hex());
    assert_eq!(fs::read_dir(inside).unwrap().count(), 0);
    assert_eq!(fs::read_dir(elsewhere).unwrap().count(), 1);
}

#[test]
fn a_link_in_place_of_a_layer_is_not_followed() {
    let sample = sample("layer-link", native());
    let layer = sample.blob(&sample.layer);
    let elsewhere = sample.folder.join("elsewhere");
    fs::rename(&layer, &elsewhere).unwrap();
    symlink(&elsewhere, &layer).unwrap();
    // The content would be the right one. It is refused all the same.
    assert!(inspect(&sample.folder).is_err());
}

#[test]
fn a_reason_from_the_image_cannot_control_the_terminal() {
    let sample = sample("reason", "x\\u001b[2J\\nImage     signed");
    let text = inspect(&sample.folder).unwrap_err().to_string();
    assert!(text.contains("this computer needs"));
    assert!(text.chars().all(is_visible));
}

#[test]
fn a_package_cannot_control_the_terminal_through_its_weaknesses() {
    let packages = "Package: bash\nVersion: 1\u{1b}[2J\n";
    let sample = sample_with("version", native(), packages);
    let image = inspect(&sample.folder).unwrap();
    let version = image.contents().components[0].version.clone();
    assert!(version.contains('\u{1b}'));
    let found = |version: &str| Weaknesses::Checked {
        service: "a test".to_owned(),
        at: 0,
        found: vec![Weakness {
            component: "bash".to_owned(),
            version: version.to_owned(),
            id: "A".to_owned(),
        }],
    };
    assert!(image.accept("a test", found("1")).is_ok());
    assert!(image.accept("a test", found(&version)).is_err());
}
