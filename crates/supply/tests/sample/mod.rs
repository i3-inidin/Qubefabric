//! A small image built by the tests themselves.

use std::fs;
use std::path::{Path, PathBuf};

use qf_types::Digest;
use sha2::{Digest as _, Sha256};

/// A folder with one image. It is removed at the end of the test.
pub struct Sample {
    /// The image folder.
    pub folder: PathBuf,
    /// Digest of the image.
    pub image: Digest,
    /// Digest of its only layer.
    pub layer: Digest,
}

impl Sample {
    /// Path of a file in the image folder.
    pub fn blob(&self, digest: &Digest) -> PathBuf {
        self.folder.join("blobs/sha256").join(digest.hex())
    }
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

/// Builds an image for this kind of processor.
pub fn sample(test: &str, architecture: &str) -> Sample {
    sample_with(test, architecture, "Package: bash\nVersion: 5.2-1\n")
}

/// Builds an image with this package list. `architecture` is JSON.
pub fn sample_with(test: &str, architecture: &str, packages: &str) -> Sample {
    let folder = std::env::temp_dir().join(format!("qf-supply-{test}-{}", std::process::id()));
    fs::create_dir_all(folder.join("blobs/sha256")).unwrap();
    let mut archive = tar::Builder::new(Vec::new());
    for (path, text) in [
        (
            "etc/os-release",
            "ID=debian\nVERSION_ID=\"13\"\nPRETTY_NAME=\"Debian 13\"\n",
        ),
        ("var/lib/dpkg/status", packages),
        ("hello", "layer content"),
    ] {
        let mut header = tar::Header::new_ustar();
        header.set_size(text.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        archive
            .append_data(&mut header, path, text.as_bytes())
            .unwrap();
    }
    let content = archive.into_inner().unwrap();
    let layer = store(&folder, &content);
    let config = format!(
        r#"{{"os":"linux","architecture":"{architecture}",
            "config":{{"User":"101","Entrypoint":["/run"],"Cmd":["-x"],"Env":null,"StopSignal":"SIGQUIT"}},
            "rootfs":{{"type":"layers","diff_ids":["{layer}"]}}}}"#
    );
    let config_digest = store(&folder, config.as_bytes());
    let manifest = format!(
        r#"{{"schemaVersion":2,
            "config":{{"mediaType":"application/vnd.oci.image.config.v1+json","digest":"{config_digest}","size":{}}},
            "layers":[{{"mediaType":"application/vnd.oci.image.layer.v1.tar","digest":"{layer}","size":{}}}]}}"#,
        config.len(),
        content.len()
    );
    let image = store(&folder, manifest.as_bytes());
    let index = format!(
        r#"{{"schemaVersion":2,"manifests":[{{
            "mediaType":"application/vnd.oci.image.manifest.v1+json",
            "digest":"{image}","size":{}}}]}}"#,
        manifest.len()
    );
    fs::write(folder.join("index.json"), index).unwrap();
    Sample {
        folder,
        image,
        layer,
    }
}

/// Name of this computer's processor type.
pub fn native() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "amd64"
    }
}
