//! The parts of the OCI image documents that are used here.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde::de::IgnoredAny;

/// Points to a blob by checksum and size.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Descriptor {
    pub(crate) media_type: String,
    pub(crate) digest: String,
    pub(crate) size: u64,
}

/// The table of contents of an image folder.
#[derive(Debug, Deserialize)]
pub(crate) struct IndexDocument {
    pub(crate) manifests: Vec<Descriptor>,
}

/// The image manifest.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ManifestDocument {
    pub(crate) schema_version: u32,
    pub(crate) config: Descriptor,
    pub(crate) layers: Vec<Descriptor>,
    #[serde(default)]
    pub(crate) annotations: Option<BTreeMap<String, String>>,
}

/// The image configuration.
#[derive(Debug, Deserialize)]
pub(crate) struct ConfigDocument {
    pub(crate) os: String,
    pub(crate) architecture: String,
    #[serde(default)]
    pub(crate) config: Option<ProcessDocument>,
    pub(crate) rootfs: RootDocument,
}

/// Checksums of the unpacked layers, lowest layer first.
#[derive(Debug, Deserialize)]
pub(crate) struct RootDocument {
    pub(crate) diff_ids: Vec<String>,
}

/// What the image author suggests for the process. Tools write `null` as well
/// as leaving fields out, so every field is optional.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct ProcessDocument {
    pub(crate) user: Option<String>,
    pub(crate) env: Option<Vec<String>>,
    pub(crate) entrypoint: Option<Vec<String>>,
    pub(crate) cmd: Option<Vec<String>>,
    pub(crate) working_dir: Option<String>,
    pub(crate) stop_signal: Option<String>,
    pub(crate) labels: Option<BTreeMap<String, String>>,
    pub(crate) volumes: Option<BTreeMap<String, IgnoredAny>>,
    pub(crate) exposed_ports: Option<BTreeMap<String, IgnoredAny>>,
}
