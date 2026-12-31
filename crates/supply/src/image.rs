//! Finds and opens an image by its digest.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use flate2::read::MultiGzDecoder;
use qf_types::{Digest, ErrorCode, Failure, OrFail, quoted};
use serde::de::IgnoredAny;

use crate::acceptance::is_plain;
use crate::checked::{Checked, LayerReader};
use crate::document::{ConfigDocument, Descriptor, IndexDocument, ManifestDocument};
use crate::places::read_small;
use crate::trust::Approval;

/// Largest accepted JSON document of an image.
pub(crate) const DOCUMENT_LIMIT: u64 = 4 * 1024 * 1024;
/// Largest accepted unpacked layer. Stops archives that expand without end.
const LAYER_LIMIT: u64 = 8 * 1024 * 1024 * 1024;
/// Beginning of the public names for statements about the origin of an image.
const CLAIMS: &str = "org.opencontainers.image.";

/// What the image suggests for its process. The Cube manifest has the last word.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Defaults {
    /// User, as a name or number, optionally followed by `:group`.
    pub user: String,
    /// Environment as `NAME=value`.
    pub environment: Vec<String>,
    /// Program and arguments.
    pub command: Vec<String>,
    /// How many of these words stay if somebody gives other arguments.
    pub entrypoint: usize,
    /// Working directory.
    pub directory: String,
    /// Signal that asks the program to stop, for example `SIGQUIT`.
    pub stop_signal: Option<String>,
    /// Folders in which it wants to store something. Only a hint for people.
    pub folders: Vec<String>,
    /// Where it can be reached, for example `8080/tcp`. Only a hint as well.
    pub ports: Vec<String>,
}

/// An image whose documents have been verified.
#[derive(Debug)]
pub struct Image {
    digest: Digest,
    config: Digest,
    folder: PathBuf,
    defaults: Defaults,
    claims: BTreeMap<String, String>,
    layers: Vec<Layer>,
}

#[derive(Debug)]
struct Layer {
    packed: Digest,
    size: u64,
    unpacked: Digest,
    gzip: bool,
}

impl Image {
    /// Opens the approved image from a folder in OCI image layout.
    ///
    /// # Errors
    ///
    /// Fails if a document is missing, damaged, too large or not made for this
    /// kind of computer. The layers are checked while they are being read.
    pub fn open(folder: &Path, approval: &Approval) -> Result<Self, Failure> {
        Self::read(folder, approval.digest())
    }

    /// Opens the only image in a folder, before it is signed.
    pub(crate) fn only(folder: &Path) -> Result<Self, Failure> {
        Self::read(folder, &Self::digest_in(folder)?)
    }

    /// The digest of the only image in a folder. Nothing is checked yet.
    ///
    /// # Errors
    ///
    /// Fails if there is none or more than one.
    pub fn digest_in(folder: &Path) -> Result<Digest, Failure> {
        let what = "image folder";
        let data = read_small(&folder.join("index.json"), DOCUMENT_LIMIT);
        let data = data.or_fail(ErrorCode::Invalid, what)?;
        let index: IndexDocument =
            serde_json::from_slice(&data).or_fail(ErrorCode::Invalid, what)?;
        let [only] = index.manifests.as_slice() else {
            return Err(invalid("the image folder must contain exactly one image"));
        };
        parse(only)
    }

    pub(crate) fn read(folder: &Path, digest: &Digest) -> Result<Self, Failure> {
        let manifest: ManifestDocument = read_document(folder, digest, None, "image manifest")?;
        if manifest.schema_version != 2 {
            return Err(invalid("image manifest has an unknown version"));
        }
        let config_digest = parse(&manifest.config)?;
        let size = Some(manifest.config.size);
        let config: ConfigDocument =
            read_document(folder, &config_digest, size, "image configuration")?;
        if config.os != "linux" || config.architecture != architecture() {
            return Err(invalid(&format!(
                "image is made for {}/{}, this computer needs linux/{}",
                quoted(&config.os),
                quoted(&config.architecture),
                architecture()
            )));
        }
        if manifest.layers.len() != config.rootfs.diff_ids.len() {
            return Err(invalid("image manifest and configuration disagree"));
        }
        let layers = manifest
            .layers
            .iter()
            .zip(&config.rootfs.diff_ids)
            .map(|(descriptor, unpacked)| layer(descriptor, unpacked))
            .collect::<Result<_, _>>()?;

        let process = config.config.unwrap_or_default();
        let mut claims = process.labels.unwrap_or_default();
        claims.extend(manifest.annotations.unwrap_or_default());
        claims.retain(|name, value| name.starts_with(CLAIMS) && is_plain(name) && is_plain(value));
        let mut command = process.entrypoint.unwrap_or_default();
        let entrypoint = command.len();
        command.extend(process.cmd.unwrap_or_default());
        Ok(Self {
            digest: *digest,
            config: config_digest,
            folder: folder.to_owned(),
            defaults: Defaults {
                user: process.user.unwrap_or_default(),
                environment: process.env.unwrap_or_default(),
                command,
                entrypoint,
                directory: process.working_dir.unwrap_or_default(),
                stop_signal: process.stop_signal.filter(|name| !name.is_empty()),
                folders: names(process.volumes),
                ports: names(process.exposed_ports),
            },
            claims,
            layers,
        })
    }

    /// The digest that identifies this image.
    #[must_use]
    pub const fn digest(&self) -> &Digest {
        &self.digest
    }

    pub(crate) fn folder(&self) -> &Path {
        &self.folder
    }

    /// Everything the image consists of. Only layers have a known size here.
    pub(crate) fn parts(&self) -> impl Iterator<Item = (&Digest, Option<u64>)> {
        let documents = [(&self.digest, None), (&self.config, None)];
        let layers = self.layers.iter();
        documents
            .into_iter()
            .chain(layers.map(|layer| (&layer.packed, Some(layer.size))))
    }

    /// What the image says about its own origin.
    pub(crate) const fn claims(&self) -> &BTreeMap<String, String> {
        &self.claims
    }

    /// What the image suggests for its process.
    #[must_use]
    pub const fn defaults(&self) -> &Defaults {
        &self.defaults
    }

    /// Opens all layers one after the other, lowest layer first.
    pub fn layers(&self) -> impl Iterator<Item = Result<LayerReader, Failure>> + '_ {
        self.layers.iter().map(|layer| {
            let file = open_blob(&self.folder, &layer.packed)?;
            let packed = Checked::exact(file, layer.packed, layer.size);
            let unpacked: Box<dyn Read> = if layer.gzip {
                Box::new(MultiGzDecoder::new(packed))
            } else {
                Box::new(packed)
            };
            let checked = Checked::limited(unpacked, layer.unpacked, LAYER_LIMIT);
            Ok(LayerReader(Box::new(checked)))
        })
    }
}

/// Documents write lists of names as objects without any content.
fn names(all: Option<BTreeMap<String, IgnoredAny>>) -> Vec<String> {
    let names = all.unwrap_or_default().into_keys();
    names.filter(|name| is_plain(name)).collect()
}

fn layer(descriptor: &Descriptor, unpacked: &str) -> Result<Layer, Failure> {
    let gzip = match descriptor.media_type.as_str() {
        "application/vnd.oci.image.layer.v1.tar" => false,
        "application/vnd.oci.image.layer.v1.tar+gzip"
        | "application/vnd.docker.image.rootfs.diff.tar.gzip" => true,
        other => {
            let what = format!("image layer of type {}", quoted(other));
            return Err(Failure::not_available_yet(&what));
        }
    };
    Ok(Layer {
        packed: parse(descriptor)?,
        size: descriptor.size,
        unpacked: Digest::parse(unpacked).or_fail(ErrorCode::Invalid, "image configuration")?,
        gzip,
    })
}

fn read_document<T: serde::de::DeserializeOwned>(
    folder: &Path,
    digest: &Digest,
    size: Option<u64>,
    what: &str,
) -> Result<T, Failure> {
    let file = open_blob(folder, digest)?;
    let mut checked = match size {
        Some(size) if size > DOCUMENT_LIMIT => {
            return Err(invalid(&format!("{what} is too large")));
        }
        Some(size) => Checked::exact(file, *digest, size),
        None => Checked::limited(file, *digest, DOCUMENT_LIMIT),
    };
    let mut data = Vec::new();
    checked
        .read_to_end(&mut data)
        .or_fail(ErrorCode::Denied, what)?;
    serde_json::from_slice(&data).or_fail(ErrorCode::Invalid, what)
}

pub(crate) fn open_blob(folder: &Path, digest: &Digest) -> Result<File, Failure> {
    let path = folder.join("blobs/sha256").join(digest.hex());
    // Only regular files: a pipe or device would block or never end.
    let regular = path.symlink_metadata().is_ok_and(|data| data.is_file());
    if !regular {
        return Err(Failure::new(
            ErrorCode::MissingProof,
            format!("the image folder does not contain {digest}"),
        ));
    }
    File::open(&path).or_fail(ErrorCode::Unavailable, "cannot open image file")
}

fn parse(descriptor: &Descriptor) -> Result<Digest, Failure> {
    Digest::parse(&descriptor.digest).or_fail(ErrorCode::Invalid, "image manifest")
}

fn invalid(text: &str) -> Failure {
    Failure::new(ErrorCode::Invalid, text)
}

/// Name of this computer's processor type in image documents.
const fn architecture() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "amd64"
    }
}
