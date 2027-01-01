//! Where a Cube comes back from, and what of it is wanted.

use std::path::PathBuf;

use qf_backup::{Blocks, CubeCopy, Holder, Name, Pair, Place, Private, Sheet, VolumeCopy};
use qf_capability::Site;
use qf_crypto::{PublicKey, bytes};
use qf_runtime::{Cube, Manifest};
use qf_supply::Trust;
use qf_types::{ErrorCode, Failure, Id, date};
use qf_volume::{Keys, Volume};

use super::work::purpose;
use super::{export, plan};
use crate::kms::{Vault, needed};
use crate::{keys, secrets};

/// What a person has ordered.
pub(super) enum Wish<'a> {
    /// Everything of a backup that is missing here.
    Missing(Name),
    /// One Cube of it, in place of the present one.
    One(Name, &'a str),
    /// The same under another name and without connections, to look at it.
    Trial(Name, &'a str, &'a str),
    /// A Cube from elsewhere, under this name.
    Import(&'a str, &'a str),
}

impl<'a> Wish<'a> {
    pub(super) fn of(words: &[&'a str]) -> Result<Self, Failure> {
        Ok(match words {
            ["restore", name] => Self::Missing(Name::parse(name)?),
            ["restore", name, cube] => Self::One(Name::parse(name)?, cube),
            ["backup-try", name, cube, target] => Self::Trial(Name::parse(name)?, cube, target),
            ["cube-import", export, target] => Self::Import(export, target),
            _ => return Err(crate::unknown()),
        })
    }

    /// The Cube that changes, if it is one.
    pub(super) const fn target(&self) -> Option<&'a str> {
        match self {
            Self::Missing(_) => None,
            Self::One(_, cube) => Some(*cube),
            Self::Trial(.., target) | Self::Import(_, target) => Some(*target),
        }
    }

    pub(super) const fn is_trial(&self) -> bool {
        matches!(self, Self::Trial(..))
    }

    /// What comes back, for people.
    pub(super) fn describe(&self) -> String {
        let when = |name: &Name| date(name.begun());
        match self {
            Self::Missing(name) => {
                format!(
                    "the return of everything that is missing, as of {}",
                    when(name)
                )
            }
            Self::One(name, cube) => format!("the return of cube {cube} as of {}", when(name)),
            Self::Trial(name, cube, target) => {
                format!("a trial of cube {cube} as of {}, as {target}", when(name))
            }
            Self::Import(export, target) => format!("the import of {export} as cube {target}"),
        }
    }
}

/// A backup that was opened, and what of it is wanted.
pub(super) struct Chosen {
    pub(super) sheet: Sheet,
    pub(super) private: Option<Private>,
    /// As they were called then.
    pub(super) cubes: Vec<CubeCopy>,
    pub(super) images: PathBuf,
    pub(super) blocks: Blocks,
    pub(super) host: String,
    pub(super) begun: u64,
    /// The new name, if the Cube gets one. Then nothing is replaced, and it gets
    /// no permissions.
    target: Option<Id>,
    /// Whether it must not change what this server trusts and knows.
    only_looks: bool,
}

impl Chosen {
    pub(super) fn open(wish: &Wish<'_>, passphrase: &[u8]) -> Result<Self, Failure> {
        let (place, name, cube) = match wish {
            Wish::Missing(name) => (Place::new(&plan::expect()?.folder), name.clone(), None),
            Wish::One(name, cube) | Wish::Trial(name, cube, _) => {
                let place = Place::new(&plan::expect()?.folder);
                (place, name.clone(), Some((*cube).to_owned()))
            }
            Wish::Import(export, _) => {
                let (place, name, about) = export::open(export)?;
                (place, name, about.cubes.into_iter().next())
            }
        };
        let open = |key: &Holder| match key {
            Holder::Kms(wrapped) => Vault.open(wrapped, &purpose(&name)),
            holder @ Holder::Passphrase(_) => holder.open_with(passphrase),
        };
        let about = place.about(&name)?;
        let (sheet, private) = place.read(&name, &open)?;
        let target = match wish {
            Wish::Trial(_, _, target) | Wish::Import(_, target) => {
                let target = crate::cube(target)?;
                if target.exists() {
                    let text = format!("there is a cube {} already", target.name());
                    return Err(Failure::new(ErrorCode::Conflict, text));
                }
                Some(target.name().clone())
            }
            _ => None,
        };
        let is_wanted = |copy: &&CubeCopy| match &cube {
            Some(one) => copy.name.as_str() == one,
            // What is there already stays as it is.
            None => !Cube::new(copy.name.clone()).exists(),
        };
        let cubes: Vec<CubeCopy> = sheet.cubes.iter().filter(is_wanted).cloned().collect();
        if let (Some(one), true) = (&cube, cubes.is_empty()) {
            let text = format!("there is no cube {one} in this backup");
            return Err(Failure::new(ErrorCode::Invalid, text));
        }
        Ok(Self {
            images: place.images(&name),
            blocks: place.blocks(&name),
            host: about.host,
            begun: name.begun(),
            sheet,
            private,
            cubes,
            target,
            only_looks: wish.is_trial(),
        })
    }

    /// The name that a Cube gets here.
    pub(super) fn name<'b>(&'b self, copy: &'b CubeCopy) -> &'b Id {
        self.target.as_ref().unwrap_or(&copy.name)
    }

    /// The volume as it will be here, ready to be filled.
    pub(super) fn volume(&self, copy: &CubeCopy, part: &VolumeCopy) -> Result<Volume, Failure> {
        let volume = described(copy, part)?;
        let Some(target) = &self.target else {
            return Ok(volume);
        };
        let own = self.private.as_ref();
        let key = match own.and_then(|private| private.volumes.get(part.name.as_str())) {
            Some(key) => bytes::read(key)
                .ok_or_else(|| Failure::new(ErrorCode::Invalid, "key of the volume"))?,
            None => volume.secret_key(&Vault)?,
        };
        Volume::with_key(target, &part.name, volume.size_mib(), &key, &Vault)
    }

    /// Whether this server gets the key, and how large the volume is.
    pub(super) fn check_volume(&self, copy: &CubeCopy, part: &VolumeCopy) -> Result<u64, Failure> {
        let volume = described(copy, part)?;
        let own = self.private.as_ref();
        if own.is_some_and(|private| private.volumes.contains_key(part.name.as_str())) {
            // Its key gets a new keeper.
            needed()?;
        } else {
            volume.check_key(&Vault)?;
        }
        Ok(volume.size_mib())
    }

    /// Whether a rule about these Cubes comes back as well.
    pub(super) fn concerns(&self, cubes: &[&Id]) -> bool {
        let mut names = self.cubes.iter().map(|copy| &copy.name);
        self.target.is_none() && names.any(|name| cubes.contains(&name))
    }

    pub(super) fn pair(&self, site: &Site) -> Option<&Pair> {
        self.private.as_ref()?.certificates.get(&site.name)
    }

    /// Keys that are needed for the images but not trusted here.
    pub(super) fn keys(&self) -> Result<Vec<PublicKey>, Failure> {
        let trusted = keys::trust()?;
        let mut needed: Vec<PublicKey> = Vec::new();
        for copy in &self.cubes {
            let image = Manifest::parse(copy.manifest.as_bytes())?.image;
            if trusted.approve(&self.images, &image).is_ok() {
                continue;
            }
            for pem in &self.sheet.image_keys {
                let key = PublicKey::from_pem(pem.as_bytes())?;
                let alone = Trust::new(vec![key.clone()]);
                let approves = alone.approve(&self.images, &image).is_ok();
                let listed = needed
                    .iter()
                    .any(|other| other.fingerprint() == key.fingerprint());
                if approves && self.only_looks {
                    let text = "its image is not accepted here any more. Accept it first";
                    return Err(Failure::new(ErrorCode::Denied, text));
                }
                if approves && !listed {
                    needed.push(key);
                }
            }
        }
        Ok(needed)
    }

    /// Secrets that these Cubes use: those that come back, those that stay, and
    /// those that somebody has to store again.
    pub(super) fn secrets(&self) -> Result<[Vec<String>; 3], Failure> {
        let [mut back, mut stay, mut missing] = [const { Vec::new() }; 3];
        for copy in &self.cubes {
            for one in Manifest::parse(copy.manifest.as_bytes())?.secrets {
                let kept = self.private.as_ref().filter(|_| !self.only_looks);
                let list = if secrets::exists(&one.name)? {
                    &mut stay
                } else if kept.is_some_and(|private| private.secrets.contains_key(&one.name)) {
                    &mut back
                } else {
                    &mut missing
                };
                if !list.contains(&one.name) {
                    list.push(one.name);
                }
            }
        }
        Ok([back, stay, missing])
    }
}

fn described(copy: &CubeCopy, part: &VolumeCopy) -> Result<Volume, Failure> {
    Volume::from_about(copy.name.clone(), part.name.clone(), &part.about)
}
