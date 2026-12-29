//! Finds out which packages an image consists of.
//!
//! The package databases of Debian and Alpine inside the image are read.
//! Programs that were copied into the image without a package do not appear
//! there. The list says what is known, not that nothing else is inside.

use std::collections::BTreeMap;
use std::io::Read;

use qf_types::{Digest, ErrorCode, Failure, OrFail};
use serde_json::json;

use crate::checked::LayerReader;

/// Largest accepted package database.
const FILE_LIMIT: u64 = 64 * 1024 * 1024;
const DEBIAN: &str = "var/lib/dpkg/status";
/// Images without a package manager keep one file per package here.
const DEBIAN_FOLDER: &str = "var/lib/dpkg/status.d/";
const ALPINE: [&str; 2] = ["lib/apk/db/installed", "usr/lib/apk/db/installed"];
const SYSTEM: [&str; 2] = ["etc/os-release", "usr/lib/os-release"];

/// An installed package.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Component {
    /// Name of the package.
    pub name: String,
    /// Its version.
    pub version: String,
    /// The source it was built from. Known weaknesses are listed under it.
    pub source: String,
    /// Version of the source.
    pub source_version: String,
}

/// The distribution inside an image.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct System {
    /// Short name, for example `debian`.
    pub id: String,
    /// Version, for example `13`.
    pub version: String,
    /// Name for people.
    pub name: String,
}

/// Everything known about the content of an image.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Contents {
    /// The distribution, if the image names one.
    pub system: Option<System>,
    /// All packages, sorted.
    pub components: Vec<Component>,
}

impl Contents {
    /// The list in the CycloneDX format, which other tools can read. The same
    /// image always leads to the same text.
    pub(crate) fn to_list(&self, image: &Digest) -> Result<Vec<u8>, Failure> {
        let (id, version) = self
            .system
            .as_ref()
            .map_or(("", ""), |system| (system.id.as_str(), system.version.as_str()));
        let kind = if id == "alpine" { "apk" } else { "deb" };
        let entries = self.components.iter().map(|one| {
            let address = format!(
                "pkg:{kind}/{}/{}@{}?distro={}-{}",
                encode(id),
                encode(&one.name),
                encode(&one.version),
                encode(id),
                encode(version)
            );
            json!({ "type": "library", "name": one.name, "version": one.version, "purl": address })
        });
        let list = json!({
            "bomFormat": "CycloneDX",
            "specVersion": "1.6",
            "version": 1,
            "metadata": { "component": { "type": "container", "name": image.to_string() } },
            "components": entries.collect::<Vec<_>>(),
        });
        serde_json::to_vec_pretty(&list).or_fail(ErrorCode::Invalid, "component list")
    }
}

/// Collects the files that matter, layer by layer.
#[derive(Default)]
pub(crate) struct Collector(BTreeMap<String, Vec<u8>>);

impl Collector {
    /// Reads a complete layer and confirms its checksum.
    pub(crate) fn add(&mut self, layer: LayerReader) -> Result<(), Failure> {
        let what = "image layer";
        let mut archive = tar::Archive::new(layer);
        let mut added = BTreeMap::new();
        for entry in archive.entries().or_fail(ErrorCode::Denied, what)? {
            let mut entry = entry.or_fail(ErrorCode::Denied, what)?;
            let path = {
                let path = entry.path().or_fail(ErrorCode::Denied, what)?;
                let path = path.to_string_lossy();
                path.trim_start_matches("./").trim_matches('/').to_owned()
            };
            let (folder, name) = path.rsplit_once('/').unwrap_or(("", &path));
            // A layer hides files of the layers below it with these names.
            if name == ".wh..wh..opq" {
                self.hide(folder);
            } else if let Some(name) = name.strip_prefix(".wh.") {
                self.hide(format!("{folder}/{name}").trim_start_matches('/'));
            } else if matters(&path) {
                self.hide(&path);
                if entry.header().entry_type().is_file() {
                    if entry.size() > FILE_LIMIT {
                        let text = format!("{path} in the image is too large");
                        return Err(Failure::new(ErrorCode::Invalid, text));
                    }
                    let mut data = Vec::new();
                    entry
                        .read_to_end(&mut data)
                        .or_fail(ErrorCode::Denied, what)?;
                    added.insert(path, data);
                }
            }
        }
        self.0.extend(added);
        archive
            .into_inner()
            .finish()
            .or_fail(ErrorCode::Denied, what)
    }

    fn hide(&mut self, path: &str) {
        self.0.retain(|file, _| {
            let below = file.strip_prefix(path);
            !path.is_empty() && !below.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        });
    }

    /// Reads the collected files.
    pub(crate) fn contents(&self) -> Contents {
        let text = |path: &str| {
            let data = self.0.get(path);
            data.map(|data| String::from_utf8_lossy(data).into_owned())
        };
        let mut components = Vec::new();
        for path in self.0.keys() {
            let list = text(path).unwrap_or_default();
            if path == DEBIAN || path.starts_with(DEBIAN_FOLDER) {
                components.extend(paragraphs(&list).filter_map(debian));
            } else if ALPINE.contains(&path.as_str()) {
                components.extend(paragraphs(&list).filter_map(alpine));
            }
        }
        components.sort();
        components.dedup();
        Contents {
            system: SYSTEM.iter().find_map(|path| text(path)).map(system),
            components,
        }
    }
}

fn matters(path: &str) -> bool {
    path == DEBIAN
        || (path.starts_with(DEBIAN_FOLDER) && !path.ends_with(".md5sums"))
        || ALPINE.contains(&path)
        || SYSTEM.contains(&path)
}

fn paragraphs(text: &str) -> impl Iterator<Item = &str> {
    text.split("\n\n").filter(|part| !part.trim().is_empty())
}

fn field<'a>(paragraph: &'a str, name: &str) -> Option<&'a str> {
    let mut lines = paragraph.lines();
    lines.find_map(|line| line.strip_prefix(name)?.strip_prefix(':').map(str::trim))
}

fn debian(paragraph: &str) -> Option<Component> {
    // Removed packages stay in the list for a while.
    if field(paragraph, "Status").is_some_and(|status| !status.ends_with(" installed")) {
        return None;
    }
    let (name, version) = (field(paragraph, "Package")?, field(paragraph, "Version")?);
    // `Source: openssl (3.5.4-1)`. Without it, both are the same.
    let source = field(paragraph, "Source").unwrap_or(name);
    let (source, source_version) = source
        .split_once(" (")
        .map_or((source, version), |(source, version)| {
            (source, version.trim_end_matches(')'))
        });
    Some(Component {
        name: name.to_owned(),
        version: version.to_owned(),
        source: source.to_owned(),
        source_version: source_version.to_owned(),
    })
}

fn alpine(paragraph: &str) -> Option<Component> {
    let (name, version) = (field(paragraph, "P")?, field(paragraph, "V")?);
    Some(Component {
        name: name.to_owned(),
        version: version.to_owned(),
        source: field(paragraph, "o").unwrap_or(name).to_owned(),
        source_version: version.to_owned(),
    })
}

fn system(text: String) -> System {
    let value = |key: &str| {
        let mut lines = text.lines();
        let value = lines.find_map(|line| line.strip_prefix(key)?.strip_prefix('='));
        let value = value.unwrap_or_default().trim().trim_matches(['"', '\'']);
        value.to_owned()
    };
    System {
        id: value("ID"),
        version: value("VERSION_ID"),
        name: value("PRETTY_NAME"),
    }
}

/// Writes special characters as `%XX`.
fn encode(text: &str) -> String {
    let mut encoded = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b".-_~".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collected(files: &[(&str, &str)]) -> Collector {
        let files = files
            .iter()
            .map(|&(path, text)| (path.to_owned(), text.as_bytes().to_vec()));
        Collector(files.collect())
    }

    #[test]
    fn debian_packages_name_their_source() {
        let status = "Package: libssl3t64\nStatus: install ok installed\nSource: openssl\n\
                      Version: 3.5.4-1\nDescription: x\n Version: 9\n\n\
                      Package: gone\nStatus: deinstall ok config-files\nVersion: 1\n\n\
                      Package: bash\nSource: bash (5.2-1)\nVersion: 5.2-1+b1\n";
        let contents = collected(&[
            (DEBIAN, status),
            (
                "etc/os-release",
                "ID=debian\nVERSION_ID=\"13\"\nPRETTY_NAME=\"D 13\"\n",
            ),
        ])
        .contents();
        let known: Vec<_> = contents
            .components
            .iter()
            .map(|one| {
                (
                    one.name.as_str(),
                    one.source.as_str(),
                    one.source_version.as_str(),
                )
            })
            .collect();
        assert_eq!(
            known,
            [
                ("bash", "bash", "5.2-1"),
                ("libssl3t64", "openssl", "3.5.4-1")
            ]
        );
        assert_eq!(contents.system.unwrap().version, "13");
    }

    #[test]
    fn alpine_packages_are_found() {
        let list = "C:x\nP:libcrypto3\nV:3.3.2-r0\no:openssl\n\nP:musl\nV:1.2.5-r0\n";
        let contents = collected(&[(ALPINE[0], list)]).contents();
        assert_eq!(contents.components[0].source, "openssl");
        assert_eq!(contents.components[1].source, "musl");
    }

    #[test]
    fn an_upper_layer_hides_what_is_below() {
        let mut files = collected(&[(DEBIAN, "a"), ("etc/os-release", "b")]);
        files.hide("var/lib/dp");
        assert_eq!(files.0.len(), 2, "only complete names count");
        files.hide("var/lib");
        assert_eq!(files.0.len(), 1);
        files.hide("");
        assert!(files.0.is_empty());
    }

    #[test]
    fn special_characters_do_not_break_an_address() {
        assert_eq!(encode("1:2.0+b1~x"), "1%3A2.0%2Bb1~x");
    }
}
