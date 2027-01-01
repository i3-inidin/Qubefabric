//! Everything that is permitted between Cubes and the internet, and how that may
//! change.

use std::collections::BTreeSet;

use qf_capability::{Connection, Entry, Exit, Port, Site};
use qf_types::{ErrorCode, Failure};

use crate::State;

impl State {
    /// All permitted connections, also those that follow from other rules.
    #[must_use]
    pub fn ways(&self) -> BTreeSet<Connection> {
        let mut ways: BTreeSet<Connection> = self.connections.iter().cloned().collect();
        let exits = self.exits.iter();
        ways.extend(exits.map(|exit| Connection::outward(exit.from.clone(), exit.to.is_udp())));
        ways.extend(self.sites.iter().flat_map(Site::inwards));
        let doors = self.doors().into_iter();
        ways.extend(doors.map(|entry| Connection::inward(entry.cube.clone(), entry.inside())));
        ways
    }

    /// All ports of the server that are open to the internet, also those for
    /// websites.
    #[must_use]
    pub fn doors(&self) -> Vec<Entry> {
        let mut doors = self.entries.clone();
        if !self.sites.is_empty() {
            doors.extend(Site::entries());
        }
        doors
    }

    pub(crate) fn allow_exit(&mut self, exit: Exit) -> Result<(), Failure> {
        add(&mut self.exits, exit)
    }

    pub(crate) fn withdraw_exit(&mut self, exit: &Exit) -> Result<(), Failure> {
        let count = self.exits.len();
        self.exits.retain(|other| other != exit);
        missing(count == self.exits.len(), exit)
    }

    pub(crate) fn open(&mut self, entry: Entry) -> Result<(), Failure> {
        self.is_free(entry.port)?;
        add(&mut self.entries, entry)
    }

    pub(crate) fn close(&mut self, port: Port) -> Result<(), Failure> {
        let count = self.entries.len();
        self.entries.retain(|entry| entry.port != port);
        if self.entries.len() == count {
            // The ports for websites close with the last website.
            let text = match self.is_free(port) {
                Ok(()) => format!("port {port} is not open anyway"),
                Err(failure) => failure.to_string(),
            };
            return Err(Failure::new(ErrorCode::Invalid, text));
        }
        Ok(())
    }

    pub(crate) fn add_site(&mut self, site: Site) -> Result<(), Failure> {
        if self.sites.is_empty() {
            for entry in Site::entries() {
                self.is_free(entry.port)?;
            }
        }
        if let Some(other) = self.sites.iter().find(|other| other.name == site.name) {
            let text = format!("there is {other} already");
            return Err(Failure::new(ErrorCode::Conflict, text));
        }
        add(&mut self.sites, site)
    }

    pub(crate) fn shape_site(&mut self, new: Site) -> Result<(), Failure> {
        let site = self.sites.iter_mut().find(|site| site.name == new.name);
        let Some(site) = site else {
            let text = format!("there is no website {}", new.name);
            return Err(Failure::new(ErrorCode::Invalid, text));
        };
        *site = new;
        self.sites.sort();
        Ok(())
    }

    pub(crate) fn remove_site(&mut self, name: &str) -> Result<(), Failure> {
        let count = self.sites.len();
        self.sites.retain(|site| site.name != name);
        if self.sites.len() == count {
            let text = format!("there is no website {name}");
            return Err(Failure::new(ErrorCode::Invalid, text));
        }
        Ok(())
    }

    fn is_free(&self, port: Port) -> Result<(), Failure> {
        let doors = self.doors();
        let Some(entry) = doors.iter().find(|entry| entry.port == port) else {
            return Ok(());
        };
        let text = if self.entries.contains(entry) {
            format!("already in use: {entry}")
        } else {
            format!("port {port} is used for the websites of this server")
        };
        Err(Failure::new(ErrorCode::Conflict, text))
    }
}

/// Adds a rule and keeps the list in order.
fn add<T: Ord + std::fmt::Display>(rules: &mut Vec<T>, rule: T) -> Result<(), Failure> {
    if rules.contains(&rule) {
        let text = format!("{rule} is allowed already");
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    rules.push(rule);
    rules.sort();
    Ok(())
}

fn missing(is_missing: bool, rule: &impl std::fmt::Display) -> Result<(), Failure> {
    if is_missing {
        let text = format!("{rule} is not allowed anyway");
        return Err(Failure::new(ErrorCode::Invalid, text));
    }
    Ok(())
}
