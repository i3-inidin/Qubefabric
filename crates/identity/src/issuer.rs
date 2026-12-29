//! The local issuer and its memory of what it has issued.

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use qf_crypto::{PublicKey, SigningKey};
use qf_service::store;
use qf_types::{ErrorCode, Failure, Generation, Id, OrFail};

use crate::binding::{Domain, Identity, Request};

/// Confirms identities on this server.
pub struct Issuer {
    folder: PathBuf,
    key: SigningKey,
    public: PublicKey,
}

impl Issuer {
    /// Opens the issuer in this folder. The first time, it creates its key.
    ///
    /// # Errors
    ///
    /// Fails if the key is damaged. A new one is never created in its place:
    /// that would silently replace the origin of all identities.
    pub fn open(folder: &Path) -> Result<Self, Failure> {
        let what = "cannot open the issuer";
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(folder)
            .or_fail(ErrorCode::Unavailable, what)?;
        let _lock = lock(folder)?;
        let file = folder.join("key.pem");
        let key = match fs::read(&file) {
            Ok(pem) => SigningKey::from_pem(&pem)?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                let key = SigningKey::generate()?;
                store(&file, &key.to_pem()?).or_fail(ErrorCode::Unavailable, what)?;
                key
            }
            Err(error) => return Err(error).or_fail(ErrorCode::Unavailable, what),
        };
        Ok(Self {
            folder: folder.to_owned(),
            public: key.public()?,
            key,
        })
    }

    /// The key with which others check identities of this issuer.
    #[must_use]
    pub const fn public(&self) -> &PublicKey {
        &self.public
    }

    /// Confirms the identity of a new run. `domain` is what the local authority
    /// has just confirmed.
    ///
    /// Each run gets at most one identity: the generation must be higher than
    /// every one before. The new state is stored before the identity is given
    /// out, so an interruption can only waste a number, never use it twice.
    ///
    /// # Errors
    ///
    /// `Denied` if the request is not genuine, `Stale` if it belongs to another
    /// server, epoch or server start, `Conflict` if this or a later
    /// run already has an identity.
    pub fn issue(&self, request: Request, domain: &Domain) -> Result<Identity, Failure> {
        if !request.is_genuine() {
            let text = "the request does not prove ownership of its key";
            return Err(Failure::new(ErrorCode::Denied, text));
        }
        if request.binding.domain != *domain {
            let text = "the request does not belong to the current epoch of this server";
            return Err(Failure::new(ErrorCode::Stale, text));
        }
        let _lock = lock(&self.folder)?;
        let cube = request.binding.service.clone();
        let latest = self.latest(&cube)?;
        if latest.is_some_and(|latest| request.binding.generation <= latest) {
            let text = format!("this run of cube {cube} cannot get another identity");
            return Err(Failure::new(ErrorCode::Conflict, text));
        }
        let identity = Identity::confirm(request, &self.key)?;
        let what = "cannot store the identity";
        let data = serde_json::to_vec(&identity.to_document());
        let data = data.or_fail(ErrorCode::Unavailable, what)?;
        store(&self.file(&cube), &data).or_fail(ErrorCode::Unavailable, what)?;
        Ok(identity)
    }

    /// The latest generation of a Cube that has received an identity.
    fn latest(&self, cube: &Id) -> Result<Option<Generation>, Failure> {
        let data = match fs::read(self.file(cube)) {
            Ok(data) => data,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => {
                return Err(error).or_fail(ErrorCode::Unavailable, "cannot read identities");
            }
        };
        serde_json::from_slice(&data)
            .ok()
            .and_then(Identity::from_document)
            .filter(|identity| {
                identity.binding().service == *cube && identity.is_from(&self.public)
            })
            .map(|identity| Some(identity.binding().generation))
            .ok_or_else(|| {
                let text = format!("the issuer's memory of cube {cube} is damaged");
                Failure::new(ErrorCode::UnknownOutcome, text)
            })
    }

    fn file(&self, cube: &Id) -> PathBuf {
        self.folder.join(format!("{cube}.json"))
    }
}

fn lock(folder: &Path) -> Result<File, Failure> {
    let what = "cannot lock the issuer";
    let mut options = OpenOptions::new();
    options.create(true).truncate(false).write(true).mode(0o600);
    let file = options.open(folder.join(".lock"));
    let file = file.or_fail(ErrorCode::Unavailable, what)?;
    file.lock().or_fail(ErrorCode::Unavailable, what)?;
    Ok(file)
}
