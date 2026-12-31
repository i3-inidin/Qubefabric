//! What the files of an image look like together, once all layers lie on top of
//! each other. Only names are kept, and the few texts that say how the program
//! wants to run.

use std::collections::BTreeMap;
use std::io::Read;

use tar::{Entry, EntryType, Header};

/// Most that is kept in memory for all names and texts.
const LIMIT: usize = 64 * 1024 * 1024;
/// What an entry needs besides its name.
const ENTRY: usize = 128;
/// Largest text that is of interest.
const TEXT: u64 = 256 * 1024;
/// The list of users.
pub(crate) const USERS: &str = "etc/passwd";

/// What lies at a place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// Anything that is no folder.
    File,
    /// A folder.
    Folder {
        /// Number of the user it belongs to.
        owner: u64,
        /// Its permissions.
        mode: u32,
        /// The layer that brought it. The lowest one is the distribution.
        layer: usize,
    },
}

impl Kind {
    /// Whether it is a folder of this user.
    pub(crate) const fn is_of(self, user: u64) -> bool {
        matches!(self, Self::Folder { owner, .. } if owner == user)
    }
}

/// All names of an image. Paths have no slash at their beginning or end.
#[derive(Debug, Default)]
pub(crate) struct Layout {
    pub(crate) entries: BTreeMap<String, Kind>,
    /// The list of users, and scripts that begin the program.
    pub(crate) texts: BTreeMap<String, String>,
    layers: usize,
    /// There are too many names. Then nothing is known, instead of something wrong.
    full: bool,
}

/// One layer that is being read.
#[derive(Debug, Default)]
pub(crate) struct Layer {
    number: usize,
    entries: BTreeMap<String, Kind>,
    texts: BTreeMap<String, String>,
    /// Places that hide what is below them, and whether they do so themselves.
    hidden: Vec<(String, bool)>,
    room: usize,
    full: bool,
}

impl Layout {
    /// Begins the next layer.
    pub(crate) fn next(&self) -> Layer {
        let names = self.entries.keys().map(|name| name.len() + ENTRY);
        let texts = self.texts.values().map(String::len);
        Layer {
            number: self.layers,
            room: LIMIT.saturating_sub(names.chain(texts).sum()),
            full: self.full,
            ..Layer::default()
        }
    }

    /// Puts a complete layer on top.
    pub(crate) fn put(&mut self, layer: Layer) {
        self.layers += 1;
        if layer.full {
            *self = Self {
                full: true,
                ..Self::default()
            };
            return;
        }
        for (path, itself) in &layer.hidden {
            self.hide(path, *itself);
        }
        for (path, mut kind) in layer.entries {
            let before = self.entries.get(&path).copied();
            match (&mut kind, before) {
                // It is still the folder of the lower layer.
                (Kind::Folder { layer, .. }, Some(Kind::Folder { layer: first, .. })) => {
                    *layer = first;
                }
                (Kind::File, Some(_)) => self.hide(&path, true),
                _ => {}
            }
            self.entries.insert(path, kind);
        }
        self.texts.extend(layer.texts);
    }

    fn hide(&mut self, path: &str, itself: bool) {
        let below = format!("{path}/");
        let mut gone: Vec<String> = self.below(&below).map(|(name, _)| name.clone()).collect();
        if itself {
            gone.push(path.to_owned());
        }
        for name in gone {
            self.entries.remove(&name);
            self.texts.remove(&name);
        }
    }

    /// Everything whose name begins like this.
    fn below<'a>(&'a self, start: &'a str) -> impl Iterator<Item = (&'a String, &'a Kind)> {
        let from = self.entries.range(start.to_owned()..);
        from.take_while(move |(name, _)| name.starts_with(start))
    }

    /// Whether there is no file in this folder, not even further below.
    pub(crate) fn is_empty(&self, folder: &str) -> bool {
        let start = format!("{folder}/");
        self.below(&start).all(|(_, kind)| *kind != Kind::File)
    }
}

impl Layer {
    /// Remembers one entry.
    pub(crate) fn note(&mut self, path: &str, header: &Header) {
        if path.is_empty() || !self.takes(path.len() + ENTRY) {
            return;
        }
        let kind = if header.entry_type() == EntryType::Directory {
            Kind::Folder {
                owner: header.uid().unwrap_or(0),
                mode: header.mode().unwrap_or(0),
                layer: self.number,
            }
        } else {
            Kind::File
        };
        self.entries.insert(path.to_owned(), kind);
    }

    /// Remembers that this layer hides something of the lower ones.
    pub(crate) fn hide(&mut self, path: &str, itself: bool) {
        if !path.is_empty() && self.takes(path.len() + ENTRY) {
            self.hidden.push((path.to_owned(), itself));
        }
    }

    /// Keeps the text of an entry, if it is one of those that matter.
    pub(crate) fn read<R: Read>(
        &mut self,
        path: &str,
        entry: &mut Entry<'_, R>,
    ) -> std::io::Result<()> {
        let matters = path == USERS || path.ends_with("entrypoint.sh");
        if !matters || !entry.header().entry_type().is_file() || entry.size() > TEXT {
            return Ok(());
        }
        let mut data = Vec::new();
        entry.read_to_end(&mut data)?;
        if self.takes(data.len()) {
            let text = String::from_utf8_lossy(&data).into_owned();
            self.texts.insert(path.to_owned(), text);
        }
        Ok(())
    }

    fn takes(&mut self, size: usize) -> bool {
        match self.room.checked_sub(size) {
            Some(rest) if !self.full => {
                self.room = rest;
                true
            }
            _ => {
                self.full = true;
                self.entries.clear();
                self.texts.clear();
                self.hidden.clear();
                false
            }
        }
    }
}

#[cfg(test)]
impl Layout {
    /// Puts a layer on top that consists of these entries. A name with a slash at
    /// its end is a folder. The number is its owner.
    pub(crate) fn with(mut self, entries: &[(&str, u64, u32)], texts: &[(&str, &str)]) -> Self {
        let mut layer = self.next();
        for &(path, owner, mode) in entries {
            let mut header = Header::new_ustar();
            header.set_uid(owner);
            header.set_mode(mode);
            let folder = path.ends_with('/');
            header.set_entry_type(if folder {
                EntryType::Directory
            } else {
                EntryType::Regular
            });
            layer.note(path.trim_end_matches('/'), &header);
        }
        for &(path, text) in texts {
            layer.texts.insert(path.to_owned(), text.to_owned());
        }
        self.put(layer);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_upper_layer_hides_and_empties() {
        let mut layout = Layout::default().with(
            &[
                ("data/", 0, 0o755),
                ("data/old", 0, 0o644),
                ("data-2", 0, 0o644),
            ],
            &[],
        );
        assert!(!layout.is_empty("data"));
        let mut layer = layout.next();
        layer.hide("data", false);
        layout.put(layer);
        assert!(layout.is_empty("data"));
        assert!(layout.entries.contains_key("data"));
        assert!(layout.entries.contains_key("data-2"));
        let mut layer = layout.next();
        layer.hide("data", true);
        layout.put(layer);
        assert!(!layout.entries.contains_key("data"));
    }

    #[test]
    fn a_folder_keeps_the_layer_that_brought_it() {
        let layout = Layout::default()
            .with(&[("var/", 0, 0o755)], &[])
            .with(&[("var/", 7, 0o700), ("var/new/", 0, 0o755)], &[]);
        let var = Kind::Folder {
            owner: 7,
            mode: 0o700,
            layer: 0,
        };
        assert_eq!(layout.entries["var"], var);
        assert!(matches!(
            layout.entries["var/new"],
            Kind::Folder { layer: 1, .. }
        ));
    }

    #[test]
    fn too_many_names_mean_that_nothing_is_known() {
        let mut layout = Layout::default().with(&[("etc/", 0, 0o755)], &[]);
        let mut layer = layout.next();
        layer.room = 200;
        layer.hide("one", true);
        layer.hide("two", true);
        layout.put(layer);
        assert!(layout.entries.is_empty());
        let layout = layout.with(&[("data/", 0, 0o755)], &[]);
        assert!(layout.entries.is_empty());
    }
}
