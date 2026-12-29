//! Finds and opens an image by its digest.

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use flate2::read::MultiGzDecoder;
use qf_types::{Digest, ErrorCode, Failure, OrFail};

use crate::checked::{Checked, LayerReader};
use crate::document::{ConfigDocument, Descriptor, IndexDocument, ManifestDocument};
use crate::trust::Approval;

/// Largest accepted JSON document of an image.
const DOCUMENT_LIMIT: u64 = 4 * 1024 * 1024;
/// Largest accepted unpacked layer. Stops archives that expand without end.
const LAYER_LIMIT: u64 = 8 * 1024 * 1024 * 1024;

/// What the image suggests for its process. The Cube manifest has the last word.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Defaults {
    /// User, as a name or number, optionally followed by `:group`.
    pub user: String,
    /// Environment as `NAME=value`.
    pub environment: Vec<String>,
    /// Program and arguments.
    pub command: Vec<String>,
    /// Working directory.
    pub directory: String,
    /// Signal that asks the program to stop, for example `SIGQUIT`.
    pub stop_signal: Option<String>,
}

/// An image whose documents have been verified.
#[derive(Debug)]
pub struct Image {
    digest: Digest,
    folder: PathBuf,
    defaults: Defaults,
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

    /// Reads every byte of the only image in a folder, before it is signed.
    pub(crate) fn check(folder: &Path) -> Result<Digest, Failure> {
        let what = "image folder";
        let data = fs::read(folder.join("index.json")).or_fail(ErrorCode::Invalid, what)?;
        let index: IndexDocument =
            serde_json::from_slice(&data).or_fail(ErrorCode::Invalid, what)?;
        let [only] = index.manifests.as_slice() else {
            return Err(invalid("the image folder must contain exactly one image"));
        };
        let digest = parse(only)?;
        for layer in Self::read(folder, &digest)?.layers() {
            layer?.finish().or_fail(ErrorCode::Denied, "image layer")?;
        }
        Ok(digest)
    }

    fn read(folder: &Path, digest: &Digest) -> Result<Self, Failure> {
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
                config.os,
                config.architecture,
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
        let mut command = process.entrypoint.unwrap_or_default();
        command.extend(process.cmd.unwrap_or_default());
        Ok(Self {
            digest: *digest,
            folder: folder.to_owned(),
            defaults: Defaults {
                user: process.user.unwrap_or_default(),
                environment: process.env.unwrap_or_default(),
                command,
                directory: process.working_dir.unwrap_or_default(),
                stop_signal: process.stop_signal.filter(|name| !name.is_empty()),
            },
            layers,
        })
    }

    /// The digest that identifies this image.
    #[must_use]
    pub const fn digest(&self) -> &Digest {
        &self.digest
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

fn layer(descriptor: &Descriptor, unpacked: &str) -> Result<Layer, Failure> {
    let gzip = match descriptor.media_type.as_str() {
        "application/vnd.oci.image.layer.v1.tar" => false,
        "application/vnd.oci.image.layer.v1.tar+gzip"
        | "application/vnd.docker.image.rootfs.diff.tar.gzip" => true,
        other => {
            let what = format!("image layer of type {other}");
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

fn open_blob(folder: &Path, digest: &Digest) -> Result<File, Failure> {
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
