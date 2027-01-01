//! What an endpoint may do at the moment, in checked form.

use std::collections::BTreeSet;
use std::net::SocketAddr;
use std::num::NonZeroU16;

use qf_capability::{Connection, Entry, Exit, Grant, Pass, Passport, Port};
use qf_crypto::PublicKey;
use qf_identity::{Domain, Identity};
use qf_types::{ErrorCode, Failure, Id};

use crate::Outside;

/// The port of an address, if it has one.
fn port_of(place: SocketAddr, udp: bool) -> Option<Port> {
    NonZeroU16::new(place.port()).map(|number| Port::new(number, udp))
}

/// Everything the endpoint got from its supervisor, checked once.
pub struct Rights {
    pub(crate) pass: Pass,
    pub(crate) issuer: PublicKey,
    pub(crate) authority: PublicKey,
    pub(crate) own: Identity,
    outgoing: Vec<Grant>,
    incoming: Vec<(Id, Port)>,
    exits: Vec<Exit>,
    entries: Vec<Entry>,
    revision: u64,
    until: u64,
}

impl Rights {
    /// Reads a passport for the endpoint with this key.
    ///
    /// # Errors
    ///
    /// `Denied` or `Stale` if the parts do not belong together, for example
    /// because the run comes from an earlier epoch of the authority.
    pub fn read(passport: Passport, key: &PublicKey, now: u64) -> Result<Self, Failure> {
        let Passport {
            pass,
            issuer,
            sheet,
        } = passport;
        let issuer = PublicKey::from_pem(issuer.as_bytes())?;
        let domain = pass.identity().map(|own| own.binding().domain.clone());
        let domain = domain
            .filter(|domain| (&domain.host, domain.epoch) == (&sheet.host, sheet.epoch))
            .ok_or_else(|| {
                let text = "this run belongs to an earlier state of the server";
                Failure::new(ErrorCode::Denied, text)
            })?;
        let own = pass.check(key, &issuer, &domain, now)?;
        let service = &own.binding().service;
        let incoming = sheet.incoming.into_iter();
        Ok(Self {
            incoming: incoming
                .filter(|rule| rule.to == *service)
                .map(|rule| (rule.from, rule.port))
                .collect(),
            outgoing: sheet.outgoing,
            exits: sheet.exits,
            entries: sheet.entries,
            authority: PublicKey::from_pem(sheet.authority.as_bytes())?,
            revision: sheet.revision,
            until: sheet.until.min(pass.until()),
            issuer,
            pass,
            own,
        })
    }

    /// Server, epoch and server start this endpoint belongs to.
    pub(crate) fn domain(&self) -> &Domain {
        &self.own.binding().domain
    }

    /// The service this endpoint belongs to.
    #[must_use]
    pub fn service(&self) -> &Id {
        &self.own.binding().service
    }

    /// The confirmed state this is based on.
    #[must_use]
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    pub(crate) const fn is_over(&self, now: u64) -> bool {
        now >= self.until
    }

    /// The own permission to reach a service.
    pub(crate) fn grant(&self, to: &Id, port: Port) -> Option<&Grant> {
        let fits = |grant: &&Grant| (&grant.connection.to, grant.connection.port) == (to, port);
        self.outgoing.iter().find(fits)
    }

    /// Whether any port of this service may be reached.
    pub(crate) fn knows(&self, to: &str) -> Option<&Id> {
        let mut services = self.outgoing.iter().map(|grant| &grant.connection.to);
        services.find(|service| service.as_str() == to && !service.is_internet())
    }

    /// Whether the own service may go to the internet at all.
    #[must_use]
    pub fn goes_out(&self) -> bool {
        self.outgoing
            .iter()
            .any(|grant| grant.connection.to.is_internet())
    }

    /// The ports of the server that are open. Only the gateway knows them.
    #[must_use]
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Whether a Cube needs the address of this name to go where it may go.
    #[must_use]
    pub fn may_ask(&self, from: &Id, name: &str) -> bool {
        let mut exits = self.exits.iter();
        exits.any(|exit| exit.from == *from && exit.to.names(name))
    }

    /// Whether a Cube may go to this address, which it got for these names.
    #[must_use]
    pub fn may_go(&self, from: &Id, place: SocketAddr, udp: bool, names: &[String]) -> bool {
        let port = port_of(place, udp);
        self.exits.iter().any(|exit| {
            exit.from == *from && port.is_some_and(|port| exit.to.covers(place.ip(), port, names))
        })
    }

    /// Whether a rule names exactly this port of this address.
    #[must_use]
    pub fn names_exactly(&self, from: &Id, place: SocketAddr, udp: bool) -> bool {
        let port = port_of(place, udp);
        self.exits.iter().any(|exit| {
            let covers = |port| exit.to.covers(place.ip(), port, &[]);
            exit.from == *from && exit.to.is_exact() && port.is_some_and(covers)
        })
    }

    /// The single names a Cube may go to.
    #[must_use]
    pub fn names_for(&self, from: &Id) -> Vec<String> {
        let exits = self.exits.iter().filter(|exit| exit.from == *from);
        let names: BTreeSet<&str> = exits.filter_map(|exit| exit.to.name()).collect();
        names.into_iter().map(str::to_owned).collect()
    }

    pub(crate) fn permits(&self, connection: &Connection, outside: &Outside) -> bool {
        match outside {
            Outside::To(place, names) => {
                self.may_go(&connection.from, *place, connection.port.is_udp(), names)
            }
            Outside::Through(port) => self.entries.iter().any(|entry| {
                (entry.port, &entry.cube, entry.inside())
                    == (*port, &connection.to, connection.port)
            }),
        }
    }

    /// Whether a service may come in on this port.
    pub(crate) fn admits(&self, from: &Id, port: Port) -> bool {
        let mut rules = self.incoming.iter();
        rules.any(|(service, at)| (service, *at) == (from, port))
    }
}
