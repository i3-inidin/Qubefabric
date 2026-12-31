//! The documents of a registry, and the folder for the image.

use std::fs;
use std::path::Path;

use qf_types::{Digest, ErrorCode, Failure, OrFail};
use serde::Deserialize;
use serde_json::json;

/// Types of documents that describe one image or a choice of them.
pub const TYPES: &str = "application/vnd.oci.image.index.v1+json, \
    application/vnd.docker.distribution.manifest.list.v2+json, \
    application/vnd.oci.image.manifest.v1+json, \
    application/vnd.docker.distribution.manifest.v2+json";

/// Types of the configuration of an image. Old registries do not name it.
const IMAGES: [&str; 3] = [
    "application/vnd.oci.image.config.v1+json",
    "application/vnd.docker.container.image.v1+json",
    "",
];

/// Points to a further document or a part of an image.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    #[serde(default)]
    pub media_type: String,
    pub digest: String,
    pub size: u64,
    #[serde(default)]
    pub platform: Option<Platform>,
}

/// The kind of computer an image is made for.
#[derive(Debug, Clone, Deserialize)]
pub struct Platform {
    pub os: String,
    pub architecture: String,
}

/// Either one image or a choice.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Document {
    #[serde(default)]
    pub manifests: Vec<Part>,
    #[serde(default)]
    pub config: Option<Part>,
    #[serde(default)]
    pub layers: Vec<Part>,
    #[serde(default)]
    pub media_type: Option<String>,
    #[serde(default)]
    pub artifact_type: Option<String>,
}

impl Document {
    /// Reads one.
    pub fn read(data: &[u8]) -> Result<Self, Failure> {
        serde_json::from_slice(data).or_fail(ErrorCode::Invalid, "answer of the registry")
    }

    /// The image for this kind of computer, if there is a choice.
    pub fn choose(&self) -> Result<Option<&Part>, Failure> {
        if self.config.is_some() {
            return Ok(None);
        }
        let fits = |part: &&Part| {
            let platform = part.platform.as_ref();
            platform.is_some_and(|one| one.os == "linux" && one.architecture == architecture())
        };
        let found = self.manifests.iter().find(fits);
        let found = found.or(match self.manifests.as_slice() {
            [only] if only.platform.is_none() => Some(only),
            _ => None,
        });
        found.map(Some).ok_or_else(|| {
            let text = format!("there is no such image for linux/{}", architecture());
            Failure::new(ErrorCode::Invalid, text)
        })
    }

    /// The configuration of the image. Registries also keep other things, which
    /// are recognised here before anything of them is fetched.
    pub fn image(&self) -> Result<&Part, Failure> {
        let kind = self.config.as_ref().map(|one| one.media_type.as_str());
        if let Some(config) = &self.config
            && IMAGES.contains(&config.media_type.as_str())
        {
            return Ok(config);
        }
        let kinds = [kind, self.artifact_type.as_deref()];
        let is = |word: &str| kinds.iter().flatten().any(|kind| kind.contains(word));
        let text = if is("helm") {
            "this is a Helm chart, which is a package for Kubernetes, and no image. \
             Fetch the image that the chart would install"
        } else if is("signature") || is("sigstore") || is("cosign") {
            "this is only the signature of something, and no image. \
             Fetch the image by its name and version"
        } else {
            "the registry has something of this name, but it is no image"
        };
        Err(Failure::new(ErrorCode::Invalid, text))
    }
}

/// Name of this computer's processor type.
const fn architecture() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "amd64"
    }
}

/// Completes the folder: it contains this image and no other one.
pub fn complete(folder: &Path, digest: &Digest, size: usize, kind: &str) -> Result<(), Failure> {
    let image = json!({ "mediaType": kind, "digest": digest.to_string(), "size": size });
    let index = json!({ "schemaVersion": 2, "manifests": [image] });
    let layout = json!({ "imageLayoutVersion": "1.0.0" });
    for (name, content) in [("index.json", index), ("oci-layout", layout)] {
        let written = fs::write(folder.join(name), content.to_string());
        written.or_fail(ErrorCode::Unavailable, "cannot store the image")?;
    }
    Ok(())
}

/// Says how far the work has come. Only for display.
pub fn progress(folder: &Path, text: &str) {
    let _ = fs::write(folder.join("progress"), text);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_image_for_this_computer_is_chosen() {
        let part = |digest: &str, architecture: &str| {
            json!({ "digest": digest, "size": 1,
                "platform": { "os": "linux", "architecture": architecture } })
        };
        let list = json!({ "manifests": [part("a", "s390x"), part("b", architecture())] });
        let list = Document::read(list.to_string().as_bytes()).unwrap();
        assert_eq!(list.choose().unwrap().unwrap().digest, "b");
        let other = json!({ "manifests": [part("a", "s390x")] });
        let other = Document::read(other.to_string().as_bytes()).unwrap();
        assert!(other.choose().is_err());
        let one = json!({ "config": { "digest": "c", "size": 1 }, "layers": [] });
        let one = Document::read(one.to_string().as_bytes()).unwrap();
        assert!(one.choose().unwrap().is_none());
        assert_eq!(one.image().unwrap().digest, "c");
    }

    #[test]
    fn what_is_no_image_is_named() {
        let said = |config: &str, artifact: Option<&str>| {
            let data = json!({ "artifactType": artifact,
                "config": { "mediaType": config, "digest": "c", "size": 2 } });
            let document = Document::read(data.to_string().as_bytes()).unwrap();
            match document.image() {
                Ok(_) => "image".to_owned(),
                Err(failure) => failure.to_string(),
            }
        };
        assert_eq!(said(IMAGES[0], None), "image");
        assert_eq!(said(IMAGES[1], None), "image");
        let chart = said("application/vnd.cncf.helm.config.v1+json", None);
        assert!(chart.contains("Helm chart"));
        let empty = "application/vnd.oci.empty.v1+json";
        let signature = said(empty, Some("application/vnd.cncf.notary.signature"));
        assert!(signature.contains("signature"));
        assert!(said(empty, None).contains("no image"));
    }
}
