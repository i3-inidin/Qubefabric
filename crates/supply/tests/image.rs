//! Opens small images built by the test itself and then damages them.
#![allow(clippy::unwrap_used)] // Helpers in this file are used by tests only.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use qf_supply::Image;
use qf_types::{Digest, ErrorCode};
use sha2::{Digest as _, Sha256};

struct Sample {
    folder: PathBuf,
    image: Digest,
    layer: Digest,
}

impl Drop for Sample {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

fn store(folder: &Path, data: &[u8]) -> Digest {
    let digest = Digest::from_sha256(Sha256::digest(data).into());
    fs::write(folder.join("blobs/sha256").join(digest.hex()), data).unwrap();
    digest
}

fn sample(test: &str, architecture: &str) -> Sample {
    let folder = std::env::temp_dir().join(format!("qf-supply-{test}-{}", std::process::id()));
    fs::create_dir_all(folder.join("blobs/sha256")).unwrap();
    let layer = store(&folder, b"layer content");
    let config = format!(
        r#"{{"os":"linux","architecture":"{architecture}",
            "config":{{"User":"101","Entrypoint":["/run"],"Cmd":["-x"],"Env":null,"StopSignal":"SIGQUIT"}},
            "rootfs":{{"type":"layers","diff_ids":["{layer}"]}}}}"#
    );
    let config_digest = store(&folder, config.as_bytes());
    let manifest = format!(
        r#"{{"schemaVersion":2,
            "config":{{"mediaType":"application/vnd.oci.image.config.v1+json","digest":"{config_digest}","size":{}}},
            "layers":[{{"mediaType":"application/vnd.oci.image.layer.v1.tar","digest":"{layer}","size":13}}]}}"#,
        config.len()
    );
    let image = store(&folder, manifest.as_bytes());
    Sample {
        folder,
        image,
        layer,
    }
}

fn native() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "amd64"
    }
}

#[test]
fn an_intact_image_opens_and_names_its_defaults() {
    let sample = sample("intact", native());
    let image = Image::open(&sample.folder, &sample.image).unwrap();
    assert_eq!(image.defaults().command, ["/run", "-x"]);
    assert_eq!(image.defaults().stop_signal.as_deref(), Some("SIGQUIT"));
    let mut content = String::new();
    let mut layer = image.layers().next().unwrap().unwrap();
    layer.read_to_string(&mut content).unwrap();
    assert_eq!(content, "layer content");
}

#[test]
fn a_changed_document_is_denied() {
    let sample = sample("document", native());
    let path = sample.folder.join("blobs/sha256").join(sample.image.hex());
    let changed = fs::read_to_string(&path).unwrap().replace(":13", ":14");
    fs::write(&path, changed).unwrap();
    let failure = Image::open(&sample.folder, &sample.image).unwrap_err();
    assert_eq!(failure.code(), ErrorCode::Denied);
}

#[test]
fn a_changed_layer_fails_at_the_latest_when_finishing() {
    let sample = sample("layer", native());
    let image = Image::open(&sample.folder, &sample.image).unwrap();
    // Exchanged after opening: the check while reading still notices it.
    let path = sample.folder.join("blobs/sha256").join(sample.layer.hex());
    fs::write(path, b"layer cOntent").unwrap();
    assert!(image.layers().next().unwrap().unwrap().finish().is_err());
}

#[test]
fn a_missing_image_and_a_foreign_processor_are_refused() {
    let sample = sample("foreign", "s390x");
    let failure = Image::open(&sample.folder, &sample.image).unwrap_err();
    assert_eq!(failure.code(), ErrorCode::Invalid);
    let unknown = Digest::from_sha256([0; 32]);
    let failure = Image::open(&sample.folder, &unknown).unwrap_err();
    assert_eq!(failure.code(), ErrorCode::MissingProof);
}
