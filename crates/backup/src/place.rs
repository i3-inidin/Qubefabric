//! The folder with the backups of all servers that use it.

use std::fmt;
use std::fs::{self, DirBuilder};
use std::io::ErrorKind;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

use qf_crypto::digest;
use qf_crypto::secret::{protect, reveal};
use qf_service::store;
use qf_types::{ErrorCode, Failure, Id, OrFail};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::{Blocks, Holder, Kept, Map, Private, Sheet};

const READ: &str = "cannot read the backup";
const WRITE: &str = "cannot write the backup";

/// Protects a key, for example with the KMS.
pub type Seal<'a> = dyn Fn(&[u8]) -> Result<Holder, Failure> + 'a;

/// The name of one backup: a server and a time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Name {
    server: Id,
    begun: u64,
}

impl Name {
    /// Names a backup.
    #[must_use]
    pub const fn new(server: Id, begun: u64) -> Self {
        Self { server, begun }
    }

    /// Reads `<server>/<seconds since 1970>`.
    ///
    /// # Errors
    ///
    /// `Invalid` for anything else.
    pub fn parse(text: &str) -> Result<Self, Failure> {
        let parts = text.split_once('/');
        parts
            .and_then(|(server, begun)| {
                let server = Id::parse(server).ok()?;
                let begun = begun.parse().ok()?;
                Some(Self { server, begun })
            })
            .ok_or_else(|| Failure::new(ErrorCode::Invalid, "this is not the name of a backup"))
    }

    /// When it began, in seconds since 1970.
    #[must_use]
    pub const fn begun(&self) -> u64 {
        self.begun
    }
}

impl fmt::Display for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.server, self.begun)
    }
}

/// What a list shows of a backup.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct About {
    /// Host name of the server.
    pub host: String,
    /// When it was complete, in seconds since 1970.
    pub ended: u64,
    /// The Cubes in it.
    pub cubes: Vec<String>,
    /// How much is in the volumes, in MiB.
    pub filled_mib: u64,
    /// Whether secrets and private keys are in it. That takes a KMS.
    pub private: bool,
}

/// The encrypted part. The checksum binds the settings to it.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Sealed {
    key: Holder,
    #[serde(with = "qf_crypto::bytes")]
    data: Vec<u8>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Content {
    sheet: String,
    private: Private,
}

/// The folder that a person has chosen.
#[derive(Debug, Clone)]
pub struct Place(PathBuf);

impl Place {
    /// Names the folder.
    #[must_use]
    pub fn new(folder: &Path) -> Self {
        Self(folder.join("qubefabric"))
    }

    /// Prepares it. Afterwards its absence means that the disk is missing.
    ///
    /// # Errors
    ///
    /// Fails if the disk does.
    pub fn prepare(&self) -> Result<(), Failure> {
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&self.0)
            .or_fail(ErrorCode::Unavailable, WRITE)
    }

    /// Fails if the disk is missing. Otherwise a backup would fill the disk of
    /// the server, where nobody expects it.
    ///
    /// # Errors
    ///
    /// `Unavailable` with the reason.
    pub fn check(&self) -> Result<(), Failure> {
        if self.0.is_dir() {
            return Ok(());
        }
        let text = format!(
            "{} is not there. Is the disk for the backups connected?",
            self.0.display()
        );
        Err(Failure::new(ErrorCode::Unavailable, text))
    }

    /// The images of one server.
    #[must_use]
    pub fn images(&self, name: &Name) -> PathBuf {
        self.0.join(name.server.as_str()).join("images")
    }

    /// The parts of its volumes.
    #[must_use]
    pub fn blocks(&self, name: &Name) -> Blocks {
        Blocks::new(self.0.join(name.server.as_str()).join("blocks"))
    }

    fn folder(&self, name: &Name) -> PathBuf {
        let server = self.0.join(name.server.as_str());
        server.join("backups").join(name.begun.to_string())
    }

    /// Completes a backup. `seal` protects the key of the private part. The
    /// description comes last: without it there is no backup.
    ///
    /// # Errors
    ///
    /// Fails if the KMS or the disk does.
    pub fn store(
        &self,
        name: &Name,
        about: &About,
        sheet: &Sheet,
        private: Option<(&Private, &Seal<'_>)>,
    ) -> Result<(), Failure> {
        let folder = self.folder(name);
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&folder)
            .or_fail(ErrorCode::Unavailable, WRITE)?;
        let json = |data: serde_json::Result<Vec<u8>>| data.or_fail(ErrorCode::Invalid, "backup");
        let keep = |file: &str, data: &[u8]| {
            store(&folder.join(file), data).or_fail(ErrorCode::Unavailable, WRITE)
        };
        let sheet = json(serde_json::to_vec(sheet))?;
        keep("sheet.json", &sheet)?;
        if let Some((private, seal)) = private {
            // Written by hand, because the content is only borrowed.
            let content = serde_json::json!({
                "sheet": digest(&sheet).to_string(),
                "private": private,
            });
            let key = qf_crypto::random_key()?;
            let sealed = Sealed {
                key: seal(&key)?,
                data: protect(&key, content.to_string().as_bytes())?,
            };
            keep("private.json", &json(serde_json::to_vec(&sealed))?)?;
        }
        keep("about.json", &json(serde_json::to_vec(about))?)
    }

    /// All complete backups, the latest first.
    ///
    /// # Errors
    ///
    /// Fails if the folder cannot be read.
    pub fn list(&self) -> Result<Vec<(Name, About)>, Failure> {
        self.check()?;
        let mut all = Vec::new();
        for server in names(&self.0)? {
            let Ok(server) = Id::parse(&server) else {
                continue;
            };
            for begun in names(&self.0.join(server.as_str()).join("backups"))? {
                let Ok(begun) = begun.parse() else {
                    continue;
                };
                let name = Name::new(server.clone(), begun);
                // Without it, the backup was interrupted.
                if let Ok(about) = read(&self.folder(&name).join("about.json")) {
                    all.push((name, about));
                }
            }
        }
        all.sort_by_key(|(name, _)| std::cmp::Reverse(name.begun));
        Ok(all)
    }

    /// The description of one backup.
    ///
    /// # Errors
    ///
    /// Fails if there is none.
    pub fn about(&self, name: &Name) -> Result<About, Failure> {
        self.check()?;
        read(&self.folder(name).join("about.json"))
    }

    /// The settings, and the private part if there is one. `open` opens its key.
    ///
    /// # Errors
    ///
    /// `Denied` if somebody has changed them.
    pub fn read(
        &self,
        name: &Name,
        open: &dyn Fn(&Holder) -> Result<Vec<u8>, Failure>,
    ) -> Result<(Sheet, Option<Private>), Failure> {
        let folder = self.folder(name);
        let data = fs::read(folder.join("sheet.json")).or_fail(ErrorCode::Unavailable, READ)?;
        let sheet = serde_json::from_slice(&data).or_fail(ErrorCode::Invalid, READ)?;
        if !self.about(name)?.private {
            return Ok((sheet, None));
        }
        let sealed: Sealed = read(&folder.join("private.json"))?;
        let damaged = || Failure::new(ErrorCode::Denied, "the backup is damaged");
        let key = open(&sealed.key)?.try_into().map_err(|_| damaged())?;
        let content: Content = serde_json::from_slice(&reveal(&key, &sealed.data)?)
            .or_fail(ErrorCode::Invalid, READ)?;
        if content.sheet != digest(&data).to_string() {
            let text = "somebody has changed the settings in this backup";
            return Err(Failure::new(ErrorCode::Denied, text));
        }
        Ok((sheet, Some(content.private)))
    }

    /// Keeps these backups of this server, and removes everything that only others
    /// or interrupted ones need. Returns the settings of those that stay.
    ///
    /// # Errors
    ///
    /// Fails if the disk does, or if a remaining one cannot be read. Nothing it
    /// could need is removed then.
    pub fn tidy(&self, server: &Id, kept: Kept) -> Result<Vec<Sheet>, Failure> {
        let what = "cannot remove old backups";
        let all = self.list()?.into_iter().map(|(name, _)| name);
        let mut own: Vec<Name> = all.filter(|name| name.server == *server).collect();
        let begun: Vec<u64> = own.iter().map(Name::begun).collect();
        let kept = kept.choose(&begun);
        own.retain(|name| kept.contains(&name.begun));
        let place = self.0.join(server.as_str()).join("backups");
        for begun in names(&place)? {
            if !own.iter().any(|name| name.begun.to_string() == begun) {
                // First what makes it a backup.
                let _ = fs::remove_file(place.join(&begun).join("about.json"));
                fs::remove_dir_all(place.join(&begun)).or_fail(ErrorCode::Unavailable, what)?;
            }
        }
        let sheets: Vec<Sheet> = own
            .iter()
            .map(|name| read(&self.folder(name).join("sheet.json")))
            .collect::<Result<_, _>>()?;
        let maps: Vec<Map> = sheets
            .iter()
            .flat_map(|sheet| &sheet.cubes)
            .flat_map(|cube| cube.volumes.iter().map(|volume| volume.map.clone()))
            .collect();
        Blocks::new(self.0.join(server.as_str()).join("blocks")).sweep(&maps)?;
        Ok(sheets)
    }
}

fn read<T: DeserializeOwned>(file: &Path) -> Result<T, Failure> {
    let data = fs::read(file).or_fail(ErrorCode::Unavailable, READ)?;
    serde_json::from_slice(&data).or_fail(ErrorCode::Invalid, READ)
}

fn names(folder: &Path) -> Result<Vec<String>, Failure> {
    let entries = match fs::read_dir(folder) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        entries => entries.or_fail(ErrorCode::Unavailable, READ)?,
    };
    let names = entries.filter_map(|entry| entry.ok()?.file_name().into_string().ok());
    Ok(names.collect())
}

#[cfg(test)]
mod tests {
    use qf_kms::{Kms, Wrapped};

    use super::*;

    fn wrapped(key: &[u8]) -> Holder {
        Holder::Kms(Wrapped {
            kms: Kms {
                address: "https://kms.example.org".to_owned(),
                authority: String::new(),
                key: "one".to_owned(),
                ..Kms::default()
            },
            // Good enough for a test.
            text: qf_crypto::bytes::web_text(key),
        })
    }

    fn empty() -> Sheet {
        Sheet {
            cubes: Vec::new(),
            connections: Vec::new(),
            exits: Vec::new(),
            entries: Vec::new(),
            sites: Vec::new(),
            image_keys: Vec::new(),
        }
    }

    #[test]
    fn a_backup_is_found_read_and_replaced_by_later_ones() {
        let folder = std::env::temp_dir().join(format!("qf-place-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let place = Place::new(&folder);
        assert!(place.check().is_err());
        place.prepare().unwrap();
        let server = Id::parse("one").unwrap();
        let mut private = Private::default();
        let secret = ("password".to_owned(), "swordfish".to_owned());
        private.secrets.extend([secret]);
        let about = About {
            host: "server".to_owned(),
            ended: 1,
            cubes: Vec::new(),
            filled_mib: 0,
            private: true,
        };
        let used = std::cell::RefCell::new(Vec::new());
        let seal = |key: &[u8]| {
            *used.borrow_mut() = key.to_vec();
            Ok(wrapped(key))
        };
        for begun in [100, 200, 300] {
            let name = Name::new(server.clone(), begun);
            let content = Some((&private, &seal as &Seal<'_>));
            place.store(&name, &about, &empty(), content).unwrap();
        }
        let kept = Kept {
            latest: 2,
            weeks: 0,
            months: 0,
        };
        assert_eq!(place.tidy(&server, kept).unwrap().len(), 2);
        let all = place.list().unwrap();
        let names: Vec<String> = all.iter().map(|(name, _)| name.to_string()).collect();
        assert_eq!(names, ["one/300", "one/200"]);

        let name = Name::parse("one/300").unwrap();
        let open = |_: &Holder| Ok(used.borrow().clone());
        let (_, content) = place.read(&name, &open).unwrap();
        assert_eq!(content.unwrap().secrets["password"], "swordfish");
        let sheet = place.folder(&name).join("sheet.json");
        let changed = fs::read_to_string(&sheet).unwrap().replace('{', "{ ");
        fs::write(&sheet, changed).unwrap();
        let failure = place.read(&name, &open).unwrap_err();
        assert!(failure.to_string().contains("changed"));
        assert!(Name::parse("../one/3").is_err());
        fs::remove_dir_all(folder).unwrap();
    }
}
