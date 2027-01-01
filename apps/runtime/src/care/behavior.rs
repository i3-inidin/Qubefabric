//! Notices when a Cube does something strange.

use std::path::PathBuf;
use std::thread::sleep;
use std::time::Duration;

use qf_runtime::{Cube, Sign, consumed, signs};
use qf_types::{Failure, Id, now};
use serde::{Deserialize, Serialize};

use super::seen::{Seen, image};
use super::settings::{Care, Reaction, load, place, save};
use super::work::{react, record};

const INTERVAL: Duration = Duration::from_secs(5);
/// More than that about one Cube helps nobody.
const MOST: usize = 50;

/// What was noticed about one Cube.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Notices {
    /// Nobody knows about this yet.
    pub open: Vec<Notice>,
    /// Somebody has seen it and found it all right.
    pub known: Vec<String>,
}

/// One thing that was noticed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Notice {
    #[serde(flatten)]
    pub sign: Sign,
    pub since: u64,
}

impl Notices {
    fn file(cube: &Id) -> PathBuf {
        place().join("notices").join(format!("{cube}.json"))
    }

    pub fn of(cube: &Id) -> Result<Self, Failure> {
        Ok(load(&Self::file(cube))?.unwrap_or_default())
    }

    /// Somebody knows about all of them. Returns how many that were.
    pub fn note(cube: &Id) -> Result<usize, Failure> {
        let mut notices = Self::of(cube)?;
        let open = std::mem::take(&mut notices.open);
        let count = open.len();
        if count > 0 {
            notices
                .known
                .extend(open.into_iter().map(|one| one.sign.key));
            save(&Self::file(cube), &notices)?;
        }
        Ok(count)
    }

    pub fn forget(cube: &Id) {
        let _ = std::fs::remove_file(Self::file(cube));
    }

    /// Adds what is new, and returns it.
    fn add(&mut self, signs: Vec<Sign>) -> Option<Sign> {
        let mut first = None;
        for sign in signs {
            let is_known = self.known.contains(&sign.key)
                || self.open.iter().any(|one| one.sign.key == sign.key);
            if !is_known && self.open.len() < MOST {
                first.get_or_insert_with(|| sign.clone());
                let since = now();
                self.open.push(Notice { sign, since });
            }
        }
        first
    }
}

/// Looks at all Cubes, for ever.
pub fn keep() {
    loop {
        sleep(INTERVAL);
        for cube in Cube::all().unwrap_or_default() {
            // The next look follows soon.
            let _ = look(&cube);
        }
    }
}

fn look(cube: &Cube) -> Result<(), Failure> {
    if consumed(cube).is_none() {
        return Ok(());
    }
    let signs = signs(cube);
    if signs.is_empty() {
        return Ok(());
    }
    let care = Care::of(cube.name())?;
    let danger = danger(cube, &care);
    let reaction = if danger.is_some() {
        care.attack
    } else {
        care.behavior
    };
    if reaction == Reaction::Off {
        return Ok(());
    }
    let mut notices = Notices::of(cube.name())?;
    let Some(sign) = notices.add(signs) else {
        return Ok(());
    };
    save(&Notices::file(cube.name()), &notices)?;
    record("notice", cube.name(), &Ok(sign.text.clone()));
    let text = danger.map_or_else(
        || sign.text.clone(),
        |danger| format!("{}, {danger}", sign.text),
    );
    react(cube, reaction, "the watch over its behavior", &text)
}

/// Why something strange is probably an attack, if it is: others reach the Cube from the
/// internet, and there is a known way in.
fn danger(cube: &Cube, care: &Care) -> Option<String> {
    let name = cube.name();
    let state = qf_quorum::read().ok()?;
    let is_open = state.doors().iter().any(|entry| entry.cube == *name)
        || state.sites.iter().any(|site| site.cubes().contains(&name));
    if !is_open {
        return None;
    }
    let seen = Seen::of(&image(cube).ok()?).ok()??;
    let mut found = seen.found.iter();
    let weakness = found.find(|one| care.severity.includes(one.score))?;
    Some(format!(
        "it can be reached from the internet, and {} in {} is known",
        weakness.id, weakness.component
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_is_noticed_once() {
        let sign = |key: &str| Sign {
            key: key.to_owned(),
            text: key.to_owned(),
        };
        let mut notices = Notices {
            known: vec!["a".to_owned()],
            ..Notices::default()
        };
        assert!(notices.add(vec![sign("a")]).is_none());
        assert_eq!(notices.add(vec![sign("a"), sign("b")]), Some(sign("b")));
        assert!(notices.add(vec![sign("b")]).is_none());
        assert_eq!(notices.open.len(), 1);
    }
}
