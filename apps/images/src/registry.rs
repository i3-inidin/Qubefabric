//! Fetches an image from a registry, as the OCI distribution specification says.

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};

use qf_crypto::digest;
use qf_curl::{Proof, Request, USUAL_PATIENCE, header, send};
use qf_supply::Reference;
use qf_types::{Digest, ErrorCode, Failure, OrFail};
use serde_json::Value;

use crate::documents::{Document, Part, TYPES, complete, progress};

/// Largest document.
const DOCUMENT_LIMIT: u64 = 4 * 1024 * 1024;
/// Largest image. Its parts are packed.
const IMAGE_LIMIT: u64 = 32 * 1024 * 1024 * 1024;
/// So much of the disk stays free.
const RESERVE: u64 = 1024 * 1024 * 1024;
const STORE: &str = "cannot store the image";

/// One image at its registry, and the folder it is to be stored in.
pub struct Registry<'a> {
    reference: &'a Reference,
    account: Option<(String, String)>,
    folder: &'a Path,
    token: RefCell<Option<String>>,
}

impl<'a> Registry<'a> {
    /// Names what is to be fetched.
    pub const fn new(
        reference: &'a Reference,
        account: Option<(String, String)>,
        folder: &'a Path,
    ) -> Self {
        Self {
            reference,
            account,
            folder,
            token: RefCell::new(None),
        }
    }

    /// Fetches it completely. Its parts are only compared with their checksums
    /// when the image is read.
    pub fn fetch(&self) -> Result<(), Failure> {
        progress(self.folder, "asking the registry");
        fs::create_dir_all(self.folder.join("blobs/sha256"))
            .or_fail(ErrorCode::Unavailable, STORE)?;
        let (found, data, document) = self.find()?;
        self.parts(document.image()?, &document.layers)?;
        let stored = fs::write(self.blob(&found), &data);
        stored.or_fail(ErrorCode::Unavailable, STORE)?;
        let usual = "application/vnd.oci.image.manifest.v1+json".to_owned();
        let kind = document.media_type.unwrap_or(usual);
        complete(self.folder, &found, data.len(), &kind)
    }

    /// Which image the registry has under this name now. Nothing else of it is
    /// fetched.
    pub fn newest(&self) -> Result<Digest, Failure> {
        self.find().map(|(found, ..)| found)
    }

    /// Finds the document that describes the image for this computer.
    fn find(&self) -> Result<(Digest, Vec<u8>, Document), Failure> {
        let wanted = self.reference.digest.as_ref();
        let name = wanted.map_or_else(|| self.reference.tag.clone(), Digest::to_string);
        let (mut found, mut data) = self.document(&name, wanted)?;
        let mut document = Document::read(&data)?;
        if let Some(part) = document.choose()? {
            let wanted = parse(part)?;
            (found, data) = self.document(&wanted.to_string(), Some(&wanted))?;
            document = Document::read(&data)?;
        }
        Ok((found, data, document))
    }

    /// Fetches the configuration and all layers.
    fn parts(&self, config: &Part, layers: &[Part]) -> Result<(), Failure> {
        if layers
            .iter()
            .any(|layer| layer.media_type.ends_with("zstd"))
        {
            return Err(Failure::not_available_yet("an image packed with zstd"));
        }
        let sizes = layers.iter().map(|layer| layer.size);
        let total = sizes.fold(config.size, u64::saturating_add);
        let free = rustix::fs::statvfs(self.folder);
        let free = free.or_fail(ErrorCode::Unavailable, "disk")?;
        let free = free.f_bavail.saturating_mul(free.f_frsize);
        // Unpacked and copied, an image takes several times its size.
        if total > IMAGE_LIMIT || total.saturating_mul(4) > free.saturating_sub(RESERVE) {
            let text = format!(
                "the image has {} MiB. That is too much for this disk",
                total >> 20
            );
            return Err(Failure::new(ErrorCode::Exhausted, text));
        }
        let mut before = 0;
        for part in std::iter::once(config).chain(layers) {
            let digest = parse(part)?;
            let target = self.blob(&digest);
            let path = format!("blobs/{digest}");
            self.get(&path, "*/*", &target, part.size, &|size| {
                let done = before + size;
                let text = format!("{} of {} MiB", done >> 20, total.div_ceil(1 << 20));
                progress(self.folder, &text);
            })?;
            let _ = fs::remove_file(target.with_extension("head"));
            before += part.size;
        }
        Ok(())
    }

    /// Fetches a document and names it by its content.
    fn document(&self, name: &str, wanted: Option<&Digest>) -> Result<(Digest, Vec<u8>), Failure> {
        let to = self.folder.join("document");
        let path = format!("manifests/{name}");
        self.get(&path, TYPES, &to, DOCUMENT_LIMIT, &|_| {})?;
        let data = fs::read(&to).or_fail(ErrorCode::Unavailable, STORE)?;
        let found = digest(&data);
        if wanted.is_some_and(|wanted| *wanted != found) {
            let text = "the registry has sent something else than what was asked for";
            return Err(Failure::new(ErrorCode::Denied, text));
        }
        Ok((found, data))
    }

    /// Fetches something, and signs in first if the registry asks for that.
    fn get(
        &self,
        path: &str,
        accept: &str,
        to: &Path,
        limit: u64,
        watch: &dyn Fn(u64),
    ) -> Result<(), Failure> {
        let Reference { registry, name, .. } = self.reference;
        let host = if registry == "docker.io" {
            "registry-1.docker.io"
        } else {
            registry
        };
        let address = format!("https://{host}/v2/{name}/{path}");
        for attempt in 0..2 {
            let token = self.token.borrow().clone();
            let proof = match (&token, &self.account) {
                (Some(token), _) => Proof::Token(token),
                (None, Some((name, password))) if attempt > 0 => Proof::Account(name, password),
                _ => Proof::None,
            };
            let request = Request {
                address: &address,
                proof,
                accept,
                to,
                limit,
                send: None,
                authority: None,
                user: None,
                patience: USUAL_PATIENCE,
            };
            match send(&request, watch)? {
                200 => return Ok(()),
                401 if attempt == 0 => self.sign_in(to)?,
                status => return Err(self.refused(status)),
            }
        }
        Err(self.refused(401))
    }

    /// Gets a token from the place that the registry has named.
    fn sign_in(&self, answer: &Path) -> Result<(), Failure> {
        self.token.replace(None);
        let demand = header(answer, "www-authenticate").unwrap_or_default();
        let Some(fields) = demand.strip_prefix("Bearer ") else {
            // It wants name and password with every request.
            return Ok(());
        };
        let field = |name: &str| value(fields, name).unwrap_or_default();
        let address = format!(
            "{}?service={}&scope={}",
            field("realm"),
            escape(&field("service")),
            escape(&format!("repository:{}:pull", self.reference.name))
        );
        let to = self.folder.join("token");
        let proof = match &self.account {
            Some((name, password)) => Proof::Account(name, password),
            None => Proof::None,
        };
        let request = Request {
            address: &address,
            proof,
            accept: "application/json",
            to: &to,
            limit: DOCUMENT_LIMIT,
            send: None,
            authority: None,
            user: None,
            patience: USUAL_PATIENCE,
        };
        let status = send(&request, |_| {})?;
        let data = fs::read(&to);
        let _ = fs::remove_file(&to);
        if status != 200 {
            return Err(self.refused(status));
        }
        let data = data.or_fail(ErrorCode::Unavailable, "sign-in at the registry")?;
        let data: Value =
            serde_json::from_slice(&data).or_fail(ErrorCode::Invalid, "sign-in at the registry")?;
        let token = data["token"].as_str().or(data["access_token"].as_str());
        self.token.replace(token.map(str::to_owned));
        Ok(())
    }

    fn refused(&self, status: u16) -> Failure {
        let registry = &self.reference.registry;
        let (code, text) = match status {
            401 | 403 if self.account.is_some() => (
                ErrorCode::Denied,
                format!(
                    "{registry} does not accept this account for {}",
                    self.reference
                ),
            ),
            401 | 403 => (
                ErrorCode::Denied,
                format!("{registry} has no public image {}", self.reference),
            ),
            404 => (
                ErrorCode::Invalid,
                format!("there is no image {}", self.reference),
            ),
            429 => (
                ErrorCode::Unavailable,
                format!("{registry} allows no more requests at the moment, try again later"),
            ),
            _ => (
                ErrorCode::Unavailable,
                format!("{registry} answered with status {status}"),
            ),
        };
        Failure::new(code, text)
    }

    fn blob(&self, digest: &Digest) -> PathBuf {
        self.folder.join("blobs/sha256").join(digest.hex())
    }
}

fn parse(part: &Part) -> Result<Digest, Failure> {
    Digest::parse(&part.digest).or_fail(ErrorCode::Invalid, "answer of the registry")
}

/// The value of `name="value"` in a list of such pairs.
fn value(fields: &str, name: &str) -> Option<String> {
    let mut rest = fields;
    loop {
        let (key, after) = rest.split_once("=\"")?;
        let (value, next) = after.split_once('"')?;
        if key.trim_matches([',', ' ']) == name {
            return Some(value.to_owned());
        }
        rest = next;
    }
}

/// Makes a text safe as a part of an address.
fn escape(text: &str) -> String {
    let mut escaped = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'/' | b':') {
            escaped.push(char::from(byte));
        } else {
            escaped.push_str(&format!("%{byte:02X}"));
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_demand_of_a_registry_is_understood() {
        let fields = r#"realm="https://auth.example.org/token",service="example.org""#;
        assert_eq!(value(fields, "service").unwrap(), "example.org");
        assert_eq!(
            value(fields, "realm").unwrap(),
            "https://auth.example.org/token"
        );
        assert!(value(fields, "scope").is_none());
        assert_eq!(escape("a b&c"), "a%20b%26c");
    }
}
