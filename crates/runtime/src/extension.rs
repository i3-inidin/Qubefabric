//! Cubes that belong to another one and work on its volumes, such as a virus
//! scanner.
//!
//! An extension has an image, an identity, limits and connections of its own. The
//! Cube it belongs to neither sees it nor can it end it. It only shares the volumes
//! that its manifest names.
//!
//! The files in a volume belong to the program of its Cube. So that an extension
//! can use them, one single user number of this Cube stands for its own user, and
//! nothing else of it.

use std::os::unix::fs::MetadataExt;
use std::thread::spawn;

use qf_types::{ErrorCode, Failure, Id, OrFail};
use qf_volume::{Opened, Volume};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::cube::Cube;
use crate::record::Record;
use crate::status::{Observed, observe};
use crate::stop::{Stopped, halt};
use crate::unpack::USERS;
use crate::user::User;
use crate::wanted::latest;

/// To which Cube an extension belongs, and what it shares with it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Extends {
    /// Name of the other Cube.
    pub cube: String,
    /// Its volumes that the extension gets to see.
    pub volumes: Vec<Shared>,
}

/// A volume of another Cube.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Shared {
    /// Name of the volume.
    pub name: String,
    /// Where the extension finds it.
    pub path: String,
    /// Whether it may change something there.
    #[serde(default)]
    pub writable: bool,
}

impl Extends {
    /// The Cube it belongs to, if everything is well-formed.
    pub(crate) fn check(&self) -> Result<Id, String> {
        let owner = Id::parse(&self.cube).map_err(|_| "extends names no Cube".to_owned())?;
        if self.volumes.is_empty() {
            return Err("an extension shares at least one volume".to_owned());
        }
        for volume in &self.volumes {
            if Id::parse(&volume.name).is_err() {
                return Err(format!("{:?} is no name of a volume", volume.name));
            }
        }
        Ok(owner)
    }

    /// For people.
    pub(crate) fn describe(&self) -> Vec<String> {
        let shared = self.volumes.iter().map(|one| {
            let access = if one.writable {
                "can change it"
            } else {
                "only reads"
            };
            format!("{} at {:?}, {access}", one.name, one.path)
        });
        shared.collect()
    }

    /// Finds the open volumes. The start of `cube` is locked, so the other one
    /// cannot close them without ending it first.
    pub(crate) fn attach(&self, cube: &Cube) -> Result<Attached, Failure> {
        let owner = self.owner(cube)?;
        let runs = Record::load(&owner)?
            .map(|record| observe(&owner, &record))
            .transpose()?
            .is_some_and(|state| matches!(state, Observed::Alive { .. }));
        if !runs {
            let text = format!(
                "it belongs to cube {}, which is not running at the moment",
                self.cube
            );
            return Err(Failure::new(ErrorCode::Conflict, text));
        }
        let mut volumes = Vec::new();
        let mut owners = None;
        for shared in &self.volumes {
            let volume = self.volume(&owner, shared)?;
            let opened = volume.opened(&shared.path).ok_or_else(|| {
                let text = format!("volume {} of cube {} is closed", shared.name, self.cube);
                Failure::new(ErrorCode::Conflict, text)
            })?;
            let what = "cannot read the volume";
            let data = opened.source.metadata();
            let data = data.or_fail(ErrorCode::Unavailable, what)?;
            owners.get_or_insert((data.uid(), data.gid()));
            volumes.push((opened, shared.writable));
        }
        let Some((user, group)) = owners else {
            let text = "an extension shares at least one volume";
            return Err(Failure::new(ErrorCode::Invalid, text));
        };
        Ok(Attached {
            volumes,
            user,
            group,
        })
    }

    /// Whether all of it exists. Nothing has to run for that.
    pub(crate) fn expect(&self, cube: &Cube) -> Result<(), Failure> {
        let owner = self.owner(cube)?;
        let mut volumes = self.volumes.iter();
        volumes.try_for_each(|shared| self.volume(&owner, shared).map(|_| ()))
    }

    fn owner(&self, cube: &Cube) -> Result<Cube, Failure> {
        let owner = Id::parse(&self.cube).or_fail(ErrorCode::Invalid, "name of a Cube")?;
        if owner == *cube.name() {
            let text = "a Cube cannot be an extension of itself";
            return Err(Failure::new(ErrorCode::Invalid, text));
        }
        Ok(Cube::new(owner))
    }

    fn volume(&self, owner: &Cube, shared: &Shared) -> Result<Volume, Failure> {
        let name = Id::parse(&shared.name).or_fail(ErrorCode::Invalid, "volume name")?;
        Volume::find(owner.name(), &name)?.ok_or_else(|| {
            let text = format!("cube {} has no volume {name}", self.cube);
            Failure::new(ErrorCode::Invalid, text)
        })
    }
}

/// What an extension gets for one run.
pub(crate) struct Attached {
    /// The volumes, and whether it may change them.
    pub(crate) volumes: Vec<(Opened, bool)>,
    /// To whom they belong, as numbers of the server.
    user: u32,
    group: u32,
}

/// Which numbers of the server the users of a Cube have.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Numbers {
    first: u32,
    /// The user of the program, and which numbers stand for it instead.
    borrowed: Option<(User, u32, u32)>,
}

impl Numbers {
    pub(crate) const fn new(first: u32) -> Self {
        Self {
            first,
            borrowed: None,
        }
    }

    /// The same for an extension. Number 0 prepares the boundary and has to stay as
    /// it is, so its program never has that one.
    pub(crate) fn borrow(first: u32, user: User, from: &Attached) -> (Self, User) {
        let user = User {
            user: user.user.max(1),
            group: user.group.max(1),
        };
        let borrowed = Some((user, from.user, from.group));
        (Self { first, borrowed }, user)
    }

    pub(crate) fn user(&self, number: u32) -> u32 {
        match self.borrowed {
            Some((inside, user, _)) if inside.user == number => user,
            _ => self.first + number,
        }
    }

    pub(crate) fn group(&self, number: u32) -> u32 {
        match self.borrowed {
            Some((inside, _, group)) if inside.group == number => group,
            _ => self.first + number,
        }
    }

    /// Both lists for the container runtime, users and groups.
    pub(crate) fn lists(&self) -> (Value, Value) {
        let users = self.borrowed.map(|(inside, user, _)| (inside.user, user));
        let groups = self
            .borrowed
            .map(|(inside, _, group)| (inside.group, group));
        (list(self.first, users), list(self.first, groups))
    }
}

/// All numbers from `first` on, except for one that is found elsewhere.
fn list(first: u32, other: Option<(u32, u32)>) -> Value {
    let part = |inside: u32, outside: u32, size: u32| json!({ "containerID": inside, "hostID": outside, "size": size });
    let Some((inside, outside)) = other else {
        return json!([part(0, first, USERS)]);
    };
    let after = inside + 1;
    let parts = [
        part(0, first, inside),
        part(inside, outside, 1),
        part(after, first + after, USERS - after),
    ];
    parts.into_iter().filter(|part| part["size"] != 0).collect()
}

/// The Cubes that run as an extension of this one, with the seconds that they get
/// for their end.
fn extensions(owner: &Cube) -> Result<Vec<(Cube, u32)>, Failure> {
    let all = Cube::all()?.into_iter().filter_map(|cube| {
        let manifest = latest(&cube)?;
        let extends = manifest.extends?;
        let belongs = extends.cube == owner.name().as_str() && cube.name() != owner.name();
        belongs.then_some((cube, manifest.stop_timeout_seconds))
    });
    Ok(all.collect())
}

/// How long it can take at most to end the extensions of a Cube. In seconds.
pub(crate) fn patience(owner: &Cube) -> u64 {
    let all = extensions(owner).unwrap_or_default();
    let longest = all.iter().map(|(_, seconds)| u64::from(*seconds)).max();
    longest.unwrap_or_default()
}

/// Ends all extensions of a Cube whose program is over. Its volumes cannot be
/// closed before. They start again together with it.
pub(crate) fn end_all(owner: &Cube) -> Result<(), Failure> {
    let ends: Vec<_> = extensions(owner)?
        .into_iter()
        .map(|(cube, _)| spawn(move || halt(&cube, true)))
        .collect();
    for end in ends {
        match end.join() {
            Ok(Ok(Stopped::Ended(_) | Stopped::NeverRan)) => {}
            Ok(Err(failure)) => return Err(failure),
            Ok(Ok(Stopped::StillRunning { .. })) | Err(_) => {
                let text = "an extension of it cannot be ended";
                return Err(Failure::new(ErrorCode::UnknownOutcome, text));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn attached() -> Attached {
        Attached {
            volumes: Vec::new(),
            user: 2_000_070,
            group: 2_000_071,
        }
    }

    #[test]
    fn exactly_one_user_is_borrowed() {
        let user = User {
            user: 100,
            group: 101,
        };
        let (numbers, same) = Numbers::borrow(1_000_000, user, &attached());
        assert_eq!(same, user);
        assert_eq!(numbers.user(100), 2_000_070);
        assert_eq!(numbers.user(101), 1_000_101);
        assert_eq!(numbers.group(101), 2_000_071);
        let (users, groups) = numbers.lists();
        let expected = json!([
            { "containerID": 0, "hostID": 1_000_000, "size": 100 },
            { "containerID": 100, "hostID": 2_000_070, "size": 1 },
            { "containerID": 101, "hostID": 1_000_101, "size": USERS - 101 },
        ]);
        assert_eq!(users, expected);
        assert_eq!(groups[1]["containerID"], 101);
    }

    #[test]
    fn the_first_number_is_never_borrowed() {
        let user = User { user: 0, group: 0 };
        let (numbers, other) = Numbers::borrow(1_000_000, user, &attached());
        assert_eq!((other.user, other.group), (1, 1));
        assert_eq!(numbers.user(0), 1_000_000);
    }

    #[test]
    fn the_last_number_can_be_borrowed() {
        let last = USERS - 1;
        let user = User {
            user: last,
            group: last,
        };
        let (numbers, _) = Numbers::borrow(1_000_000, user, &attached());
        assert_eq!(numbers.lists().0.as_array().unwrap().len(), 2);
    }

    #[test]
    fn what_it_shares_is_named() {
        let extends = |cube: &str, volumes: Vec<Shared>| Extends {
            cube: cube.to_owned(),
            volumes,
        };
        let shared = |name: &str| Shared {
            name: name.to_owned(),
            path: "/scan".to_owned(),
            writable: false,
        };
        assert!(extends("shop", vec![shared("files")]).check().is_ok());
        assert!(extends("shop", Vec::new()).check().is_err());
        assert!(extends("../shop", vec![shared("files")]).check().is_err());
        assert!(extends("shop", vec![shared("a/b")]).check().is_err());
    }
}
