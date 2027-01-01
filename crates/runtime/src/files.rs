//! Files that a manifest brings along, for example a configuration or the pages of
//! a website.
//!
//! They replace those of the image and cannot be changed by the program, like
//! everything else of its image. What it is to change belongs into a volume.

use std::fs::{self, File, Permissions};
use std::io::{self, Write};
use std::os::unix::fs::{PermissionsExt, lchown};
use std::path::Path;

use qf_crypto::{bytes, digest};
use serde::Deserialize;

use crate::unpack::{self, clean};
use crate::{given, settings};

/// Most characters of all files of one Cube together.
const MOST: usize = 1024 * 1024;

/// One file.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Given {
    /// Absolute path inside the Cube.
    pub path: String,
    /// What it contains.
    pub content: String,
    /// The content is Base64, because it is no text.
    #[serde(default)]
    pub base64: bool,
    /// It is a program.
    #[serde(default)]
    pub executable: bool,
}

impl Given {
    fn data(&self) -> Result<Vec<u8>, String> {
        if !self.base64 {
            return Ok(self.content.as_bytes().to_vec());
        }
        let data = bytes::read(&self.content);
        data.ok_or_else(|| format!("the content of {} is no Base64", self.path))
    }

    /// Path, size and checksum, for people.
    pub(crate) fn describe(&self) -> String {
        let data = self.data().unwrap_or_default();
        let sum = digest(&data).to_string();
        let kind = if self.executable { ", a program" } else { "" };
        let short = sum.get(..19).unwrap_or(&sum);
        format!("{}, {} bytes{kind}, {short}", self.path, data.len())
    }
}

/// Checks everything except for the paths.
pub(crate) fn check(files: &[Given]) -> Result<(), String> {
    for file in files {
        file.data()?;
        let inside = |folder: &str| Path::new(&file.path).starts_with(folder);
        if inside(given::PLACE) || inside(settings::PLACE) {
            return Err(format!("{} belongs to the server", file.path));
        }
    }
    if files.iter().map(|file| file.content.len()).sum::<usize>() > MOST {
        let text = "the files are larger than 1 MiB together. Larger ones belong into an image \
                    or a volume";
        return Err(text.to_owned());
    }
    Ok(())
}

/// Writes them into the file system of a run, which nobody uses yet.
pub(crate) fn write(files: &[Given], root: &Path, first_user: u32) -> io::Result<()> {
    let root = root.canonicalize()?;
    for file in files {
        let failed = |text: String| io::Error::other(format!("{}: {text}", file.path));
        let relative = clean(Path::new(&file.path))?;
        let (Some(name), Some(parent)) = (relative.file_name(), relative.parent()) else {
            return Err(failed("this is no name of a file".to_owned()));
        };
        let parent = unpack::folder(&root, parent, first_user);
        let path = parent
            .map_err(|error| failed(error.to_string()))?
            .join(name);
        match path.symlink_metadata() {
            Ok(data) if data.is_dir() => {
                return Err(failed("the image has a folder there".to_owned()));
            }
            // A link is replaced, not followed.
            Ok(_) => fs::remove_file(&path)?,
            Err(_) => {}
        }
        File::create_new(&path)?.write_all(&file.data().map_err(failed)?)?;
        lchown(&path, Some(first_user), Some(first_user))?;
        let mode = if file.executable { 0o755 } else { 0o644 };
        fs::set_permissions(&path, Permissions::from_mode(mode))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, content: &str, base64: bool) -> Given {
        Given {
            path: path.to_owned(),
            content: content.to_owned(),
            base64,
            executable: false,
        }
    }

    #[test]
    fn content_is_text_or_base64() {
        assert!(check(&[file("/etc/app.conf", "a = 1\n", false)]).is_ok());
        assert_eq!(file("/icon", "AAH/", true).data().unwrap(), [0, 1, 255]);
        assert!(check(&[file("/icon", "???", true)]).is_err());
    }

    #[test]
    fn places_of_the_server_and_large_files_are_refused() {
        assert!(check(&[file("/run/secrets/password", "x", false)]).is_err());
        assert!(check(&[file("/run/secrets-of-mine", "x", false)]).is_ok());
        let large = "x".repeat(MOST / 2 + 1);
        assert!(check(&[file("/a", &large, false)]).is_ok());
        assert!(check(&[file("/a", &large, false), file("/b", &large, false)]).is_err());
    }
}
