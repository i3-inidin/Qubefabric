//! What an endpoint may do at the moment, in checked form.

use std::num::NonZeroU16;

use qf_capability::{Grant, Pass, Passport};
use qf_crypto::PublicKey;
use qf_identity::{Domain, Identity};
use qf_types::{ErrorCode, Failure, Id};

/// Everything the endpoint got from its supervisor, checked once.
pub struct Rights {
    pub(crate) pass: Pass,
    pub(crate) issuer: PublicKey,
    pub(crate) authority: PublicKey,
    pub(crate) own: Identity,
    outgoing: Vec<Grant>,
    incoming: Vec<(Id, NonZeroU16)>,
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
    pub(crate) fn grant(&self, to: &Id, port: NonZeroU16) -> Option<&Grant> {
        let fits = |grant: &&Grant| (&grant.connection.to, grant.connection.port) == (to, port);
        self.outgoing.iter().find(fits)
    }

    /// Whether any port of this service may be reached.
    pub(crate) fn knows(&self, to: &str) -> Option<&Id> {
        let mut services = self.outgoing.iter().map(|grant| &grant.connection.to);
        services.find(|service| service.as_str() == to)
    }

    /// Whether a service may come in on this port.
    pub(crate) fn admits(&self, from: &Id, port: NonZeroU16) -> bool {
        let mut rules = self.incoming.iter();
        rules.any(|(service, at)| (service, *at) == (from, port))
    }
}
