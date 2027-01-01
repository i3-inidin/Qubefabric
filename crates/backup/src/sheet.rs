//! What belongs to one backup, apart from the content of the volumes.

use std::collections::BTreeMap;

use qf_capability::{Connection, Entry, Exit, Site};
use qf_types::Id;
use serde::{Deserialize, Serialize};

use crate::Map;

/// The settings of a server at one moment. Nothing in it is secret.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Sheet {
    /// The Cubes.
    pub cubes: Vec<CubeCopy>,
    /// Who may reach whom.
    pub connections: Vec<Connection>,
    /// Which Cubes may go where on the internet.
    pub exits: Vec<Exit>,
    /// Which ports of the server lead to a Cube.
    pub entries: Vec<Entry>,
    /// The websites.
    pub sites: Vec<Site>,
    /// Keys whose signatures counted for images, as PEM.
    pub image_keys: Vec<String>,
}

/// One Cube.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CubeCopy {
    /// Its name.
    pub name: Id,
    /// Its manifest, as written.
    pub manifest: String,
    /// Whether it was supposed to run.
    pub wanted: bool,
    /// Its volumes.
    pub volumes: Vec<VolumeCopy>,
}

/// One volume.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VolumeCopy {
    /// Its name within the Cube.
    pub name: Id,
    /// Its size and its wrapped key.
    pub about: String,
    /// Its encrypted content.
    pub map: Map,
}

/// The part that nobody else may read. It is stored encrypted.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Private {
    /// Secrets by name.
    pub secrets: BTreeMap<String, String>,
    /// Certificates by website.
    pub certificates: BTreeMap<String, Pair>,
    /// Keys of volumes by name, if they go to a server that may have another KMS.
    #[serde(default)]
    pub volumes: BTreeMap<String, String>,
}

/// A certificate with its private key, in PEM form.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Pair {
    /// The certificate.
    pub certificate: String,
    /// Its private key.
    pub key: String,
    /// Whether the server renews it by itself.
    #[serde(default)]
    pub automatic: bool,
    /// Names of visitors with what proves their passwords.
    #[serde(default)]
    pub visitors: BTreeMap<String, String>,
}
