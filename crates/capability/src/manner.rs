//! How a website treats its visitors.

use std::collections::BTreeSet;
use std::fmt;
use std::num::NonZeroU16;

use qf_types::{ErrorCode, Failure, Id, OrFail};
use serde::{Deserialize, Serialize};

use crate::Net;
use crate::target::host;

/// Longest path and largest number of them for one website.
const LONGEST: usize = 200;
const MOST: usize = 50;
/// A day. Nobody waits longer for an answer.
const DAY: u32 = 24 * 60 * 60;

/// Everything about a website that is not necessary. Without any of it, all visitors
/// get all pages from one Cube.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct Manner {
    /// Paths with pages from other Cubes.
    pub paths: Vec<Branch>,
    /// Only visitors from these networks get in. Empty for everybody.
    pub from: Vec<Net>,
    /// Whether visitors need a name and a password.
    pub login: bool,
    /// Largest upload in MiB.
    pub upload_mib: Option<u32>,
    /// So many seconds an answer may take from its beginning to its end.
    pub answer_seconds: Option<u32>,
    /// So many seconds nothing may be heard of either side.
    pub silence_seconds: Option<u32>,
    /// Sends all visitors on to the website of this name.
    pub onward: Option<String>,
    /// Whether browsers are told to use only encrypted connections from now on.
    pub strict: bool,
}

/// Everything below a path comes from another Cube.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Branch {
    /// Begins with a slash and does not end with one.
    pub path: String,
    /// The Cube with these pages.
    pub cube: Id,
    /// The port at which it listens.
    pub port: NonZeroU16,
    /// Whether the Cube does not get to see the path.
    pub cut: bool,
}

impl Branch {
    /// Reads `/api=api:8080`. With a slash at the end, the Cube gets `/users` if
    /// somebody asks for `/api/users`.
    ///
    /// # Errors
    ///
    /// `Invalid` if it is none.
    pub fn parse(text: &str) -> Result<Self, Failure> {
        let read = || {
            let (path, to) = text.split_once('=')?;
            let (to, cut) = match to.strip_suffix('/') {
                Some(to) => (to, true),
                None => (to, false),
            };
            let (cube, port) = to.split_once(':')?;
            let path = path.strip_suffix('/').unwrap_or(path);
            let known = |byte: u8| byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte);
            let part = |part: &str| !matches!(part, "" | "." | "..");
            let fits = path.len() <= LONGEST
                && path.bytes().all(known)
                && path.strip_prefix('/')?.split('/').all(part);
            let cube = Id::parse(cube).ok()?;
            let port = port.parse().ok()?;
            let own = !cube.is_internet() && cube != Id::ingress();
            (fits && own).then(|| Self {
                path: path.to_owned(),
                cube,
                port,
                cut,
            })
        };
        read().ok_or_else(|| {
            let text = format!("{text:?} is no path with a Cube. For example: /api=api:8080");
            Failure::new(ErrorCode::Invalid, text)
        })
    }

    /// Reads several of them, with commas, spaces or new lines between. Longer paths
    /// come first, because they count first.
    ///
    /// # Errors
    ///
    /// `Invalid` if one of them is none, or for two of the same path.
    pub fn list(text: &str) -> Result<Vec<Self>, Failure> {
        let parts = text.split([',', ' ', '\n', '\r']);
        let parts = parts.filter(|part| !part.is_empty()).map(Self::parse);
        let mut all: Vec<Self> = parts.collect::<Result<_, _>>()?;
        all.sort_by(|one, other| {
            let length = other.path.len().cmp(&one.path.len());
            length.then_with(|| one.path.cmp(&other.path))
        });
        let paths: BTreeSet<&str> = all.iter().map(|one| &*one.path).collect();
        if paths.len() != all.len() {
            let text = "a path is named twice";
            return Err(Failure::new(ErrorCode::Invalid, text));
        }
        if all.len() > MOST {
            let text = format!("a website can have {MOST} paths of this kind");
            return Err(Failure::new(ErrorCode::Invalid, text));
        }
        Ok(all)
    }
}

impl fmt::Display for Branch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let cut = if self.cut { "/" } else { "" };
        write!(f, "{}={}:{}{cut}", self.path, self.cube, self.port)
    }
}

/// What a person wants to change. Everything that is missing stays as it is.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct Wanted {
    /// The Cube with the pages and its port, for example `web:8080`.
    pub to: Option<String>,
    /// See [`Branch::list`].
    pub paths: Option<String>,
    /// See [`Net::list`].
    pub from: Option<String>,
    /// `on` or `off`.
    pub login: Option<String>,
    /// MiB, or `any`.
    pub upload: Option<String>,
    /// Seconds, or `any`.
    pub answer: Option<String>,
    /// Seconds, or `any`.
    pub silence: Option<String>,
    /// Name of another website, or `none`.
    pub onward: Option<String>,
    /// `on` or `off`.
    pub strict: Option<String>,
}

impl Manner {
    /// This manner with the wanted changes.
    ///
    /// # Errors
    ///
    /// `Invalid` if something cannot be understood.
    pub fn with(&self, wanted: &Wanted) -> Result<Self, Failure> {
        let mut new = self.clone();
        if let Some(text) = &wanted.paths {
            new.paths = Branch::list(text)?;
        }
        if let Some(text) = &wanted.from {
            new.from = Net::list(text)?;
        }
        if let Some(text) = &wanted.login {
            new.login = switch(text)?;
        }
        if let Some(text) = &wanted.upload {
            new.upload_mib = number(text, 1024 * 1024)?;
        }
        if let Some(text) = &wanted.answer {
            new.answer_seconds = number(text, DAY)?;
        }
        if let Some(text) = &wanted.silence {
            new.silence_seconds = number(text, DAY)?;
        }
        if let Some(text) = &wanted.onward {
            new.onward = match text.as_str() {
                "" | "none" => None,
                name => Some(host(name).or_fail(ErrorCode::Invalid, "another website")?),
            };
        }
        if let Some(text) = &wanted.strict {
            new.strict = switch(text)?;
        }
        Ok(new)
    }
}

fn switch(text: &str) -> Result<bool, Failure> {
    match text {
        "on" => Ok(true),
        "off" => Ok(false),
        _ => Err(Failure::new(ErrorCode::Invalid, "please say on or off")),
    }
}

fn number(text: &str, most: u32) -> Result<Option<u32>, Failure> {
    if matches!(text, "" | "any") {
        return Ok(None);
    }
    let number = text.parse().ok().filter(|one| (1..=most).contains(one));
    number.map(Some).ok_or_else(|| {
        let text = format!("{text:?} is no number from 1 to {most}, and not any");
        Failure::new(ErrorCode::Invalid, text)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_read_and_shown() {
        let all = Branch::list("/api=api:8080/\n/api/old=legacy:80").unwrap();
        assert_eq!(all[0].to_string(), "/api/old=legacy:80");
        assert_eq!(all[1].to_string(), "/api=api:8080/");
        assert!(all[1].cut);
        for text in [
            "/=web:80",
            "api=web:80",
            "/a/../b=web:80",
            "/a//b=web:80",
            "/a?b=web:80",
            "/a=internet:80",
            "/a=ingress:80",
            "/a=web",
            "/a=web:80,/a/=api:80",
        ] {
            assert!(Branch::list(text).is_err(), "accepted {text:?}");
        }
    }

    #[test]
    fn only_what_is_wanted_changes() {
        let text = |text: &str| Some(text.to_owned());
        let wanted = Wanted {
            login: text("on"),
            upload: text("20"),
            onward: text("WWW.example.org"),
            ..Wanted::default()
        };
        let manner = Manner::default().with(&wanted).unwrap();
        assert!(manner.login && manner.upload_mib == Some(20));
        assert_eq!(manner.onward.as_deref(), Some("www.example.org"));
        let wanted = Wanted {
            upload: text("any"),
            ..Wanted::default()
        };
        let manner = manner.with(&wanted).unwrap();
        assert!(manner.login && manner.upload_mib.is_none());
        let wanted = Wanted {
            answer: text("0"),
            ..Wanted::default()
        };
        assert!(manner.with(&wanted).is_err());
    }
}
