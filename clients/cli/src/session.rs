//! Keeps the session of this person on this computer.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use qf_crypto::SigningKey;
use qf_types::{ErrorCode, Failure, OrFail};
use serde::{Deserialize, Serialize};

use crate::terminal::secret;

/// A session as stored. It ends with the server's session at the latest.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Saved {
    /// Name of the session.
    pub session: String,
    /// Private key of the session, not of the person.
    pub session_key: String,
    /// Where the personal key lies, protected by its passphrase.
    pub personal_key: PathBuf,
}

impl Saved {
    /// Loads the current session.
    pub fn load() -> Result<Self, Failure> {
        let data = match fs::read(file()?) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                let text = "you are not signed in, see: qf login";
                return Err(Failure::new(ErrorCode::Denied, text));
            }
            data => data.or_fail(ErrorCode::Unavailable, "session")?,
        };
        serde_json::from_slice(&data).or_fail(ErrorCode::Invalid, "session")
    }

    /// Stores the session, readable for this person only.
    pub fn store(&self) -> Result<(), Failure> {
        let what = "cannot store the session";
        let data = serde_json::to_vec(self).or_fail(ErrorCode::Invalid, what)?;
        forget()?;
        create(&file()?, 0o600, &data).or_fail(ErrorCode::Unavailable, what)
    }

    /// Opens the personal key with its passphrase.
    pub fn unlock(&self) -> Result<SigningKey, Failure> {
        unlock(&self.personal_key)
    }
}

/// Removes the session from this computer.
pub fn forget() -> Result<(), Failure> {
    match fs::remove_file(file()?) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result.or_fail(ErrorCode::Unavailable, "cannot remove the session"),
    }
}

/// Opens a personal key with its passphrase.
pub fn unlock(path: &Path) -> Result<SigningKey, Failure> {
    let file = fs::read_to_string(path).or_fail(ErrorCode::Invalid, "personal key")?;
    SigningKey::unlock(&file, &secret("Passphrase of your personal key: ")?)
}

/// Creates a file. An existing one is never overwritten.
pub fn create(path: &Path, mode: u32, data: &[u8]) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.create_new(true).write(true).mode(mode);
    let mut file = options.open(path)?;
    file.write_all(data)?;
    file.sync_all()
}

/// Lies in the private folder that the system provides for a signed-in user. It
/// exists in memory only and disappears when the user leaves the computer.
fn file() -> Result<PathBuf, Failure> {
    let what = "XDG_RUNTIME_DIR must name a private folder of yours";
    let missing = || Failure::new(ErrorCode::Unavailable, what);
    let folder = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
    let folder = folder
        .filter(|path| path.is_absolute())
        .ok_or_else(missing)?;
    let data = folder.metadata().or_fail(ErrorCode::Unavailable, what)?;
    let own = data.uid() == rustix::process::geteuid().as_raw();
    if !own || data.mode() & 0o077 != 0 {
        return Err(missing());
    }
    Ok(folder.join("qubefabric-prototype-session.json"))
}
