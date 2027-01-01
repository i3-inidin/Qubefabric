//! Websites.

use std::fmt;
use std::num::NonZeroU16;

use qf_types::{ErrorCode, Failure, Id, OrFail};
use serde::{Deserialize, Serialize};

use crate::target::host;
use crate::{Connection, Entry, Manner, Port, Wanted};

/// Where the ingress listens inside of its Cube. A program without any rights
/// cannot use the usual ports.
const PLAIN: u16 = 8080;
const SECURE: u16 = 8443;

/// Visitors who ask for this name get the pages of one Cube.
///
/// The Cube with the reserved name `ingress` receives them, proves with a
/// certificate that it may speak for the name, and passes each request on.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Site {
    /// Full name, as visitors enter it.
    pub name: String,
    /// The Cube with the pages.
    pub cube: Id,
    /// The port at which it listens, without encryption of its own.
    pub port: NonZeroU16,
    /// How it treats its visitors.
    #[serde(default, skip_serializing_if = "is_usual")]
    pub manner: Manner,
}

fn is_usual(manner: &Manner) -> bool {
    *manner == Manner::default()
}

impl Site {
    /// Reads a website from its parts.
    ///
    /// # Errors
    ///
    /// `Invalid` for a wrong name or port.
    pub fn parse(name: &str, cube: &str, port: &str) -> Result<Self, Failure> {
        let what = "a website looks like: www.example.org, web and 8080";
        let site = Self {
            name: Self::name(name)?,
            cube: Id::parse(cube).or_fail(ErrorCode::Invalid, what)?,
            port: port.parse().or_fail(ErrorCode::Invalid, what)?,
            manner: Manner::default(),
        };
        if site.cube.is_internet() || site.cube == Id::ingress() {
            let text = format!("{} cannot have pages of its own", site.cube);
            return Err(Failure::new(ErrorCode::Invalid, text));
        }
        Ok(site)
    }

    /// Reads the name of a website.
    ///
    /// # Errors
    ///
    /// `Invalid` if it is no full name.
    pub fn name(text: &str) -> Result<String, Failure> {
        let what = "the name of a website looks like www.example.org";
        host(text).map_err(|_| Failure::new(ErrorCode::Invalid, what))
    }

    /// This website with the wanted changes.
    ///
    /// # Errors
    ///
    /// `Invalid` if something cannot be understood.
    pub fn with(&self, wanted: &Wanted) -> Result<Self, Failure> {
        let mut new = self.clone();
        if let Some(to) = &wanted.to {
            let what = "the pages come from a Cube and its port, for example web:8080";
            let (cube, port) = to
                .split_once(':')
                .ok_or_else(|| Failure::new(ErrorCode::Invalid, what))?;
            new = Self::parse(&self.name, cube, port)?;
        }
        new.manner = self.manner.with(wanted)?;
        Ok(new)
    }

    /// How the ingress reaches the pages.
    #[must_use]
    pub fn inward(&self) -> Connection {
        Connection {
            from: Id::ingress(),
            to: self.cube.clone(),
            port: Port::tcp(self.port),
        }
    }

    /// The same for all Cubes that have pages of this website.
    #[must_use]
    pub fn inwards(&self) -> Vec<Connection> {
        let others = self.manner.paths.iter().map(|branch| Connection {
            from: Id::ingress(),
            to: branch.cube.clone(),
            port: Port::tcp(branch.port),
        });
        std::iter::once(self.inward()).chain(others).collect()
    }

    /// All Cubes that have pages of this website.
    #[must_use]
    pub fn cubes(&self) -> Vec<&Id> {
        let others = self.manner.paths.iter().map(|branch| &branch.cube);
        std::iter::once(&self.cube).chain(others).collect()
    }

    /// The two ports of the server that visitors use. They are open as soon as
    /// there is a website.
    #[must_use]
    pub fn entries() -> [Entry; 2] {
        [(80, PLAIN), (443, SECURE)].map(|(port, at)| Entry {
            port: Port::tcp(number(port)),
            cube: Id::ingress(),
            at: number(at),
            proxy_protocol: true,
        })
    }
}

impl fmt::Display for Site {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "https://{} -> {}:{}", self.name, self.cube, self.port)
    }
}

fn number(port: u16) -> NonZeroU16 {
    NonZeroU16::new(port).unwrap_or(NonZeroU16::MIN)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_website_is_complete_or_refused() {
        let site = Site::parse("WWW.example.org", "web", "8080").unwrap();
        assert_eq!(site.to_string(), "https://www.example.org -> web:8080");
        for (name, cube, port) in [
            ("*.example.org", "web", "8080"),
            ("example", "web", "8080"),
            ("example.org", "ingress", "8080"),
            ("example.org", "internet", "8080"),
            ("example.org", "web", "0"),
        ] {
            assert!(Site::parse(name, cube, port).is_err(), "{name} {cube}");
        }
        assert_eq!(
            Site::entries().map(|entry| entry.port.number().get()),
            [80, 443]
        );
    }
}
