//! The services, their user numbers and their places.

use std::path::{Path, PathBuf};
use std::time::Duration;

use qf_types::Id;

/// Everything that must survive a restart of the server.
pub const DATA: &str = "/var/lib/qubefabric-prototype";
/// Sockets and everything else that ends with the server.
pub const RUN: &str = "/run/qubefabric-prototype";

/// What `qf-web` needs to be reached from the internet. Nobody else can read it.
pub const WEB_CERTIFICATE: &str = "/run/qubefabric-prototype/web-certificate.json";

/// User numbers for Cubes: 0x70000000 to 0x7FFFFFFF, a block of 65536 for each.
/// Other programs that hand out user numbers, such as systemd and adduser, stay
/// below.
pub const FIRST_CUBE_USER: u32 = 0x7000_0000;
/// How many numbers one Cube has.
pub const CUBE_USERS: u32 = 0x1_0000;
/// The last block belongs to the services of Qubefabric. No Cube ever gets it.
pub const CUBE_LIMIT: u32 = 0x0FFF;
const FIRST_USER: u32 = FIRST_CUBE_USER + CUBE_LIMIT * CUBE_USERS;
/// Within the last block: one number for the endpoint of every Cube.
const FIRST_ENDPOINT: u32 = FIRST_USER + 0x1000;

/// Group of all endpoints. It opens their meeting places and nothing else.
pub const ENDPOINTS: u32 = FIRST_ENDPOINT - 1;
/// User and group of the program that fetches images and looks into them.
pub const IMAGES: u32 = FIRST_ENDPOINT - 2;
/// User and group of the program that fetches certificates.
pub const CERTIFICATES: u32 = FIRST_ENDPOINT - 3;
/// User and group for sending alerts.
pub const ALERTS: u32 = FIRST_ENDPOINT - 4;

/// User number of the gateway to the internet. For others it is an endpoint.
pub const GATEWAY: u32 = FIRST_ENDPOINT + CUBE_LIMIT;

/// User number for the endpoint of the Cube whose own numbers begin here.
#[must_use]
pub const fn endpoint_user(first_user: u32) -> u32 {
    FIRST_ENDPOINT + first_user.saturating_sub(FIRST_CUBE_USER) / CUBE_USERS
}

/// Whether a user number belongs to an endpoint.
#[must_use]
pub const fn is_endpoint(user: u32) -> bool {
    user >= FIRST_ENDPOINT && user <= GATEWAY
}

/// This file exists once the server is shutting down.
#[must_use]
pub fn closing() -> PathBuf {
    Path::new(RUN).join("closing")
}

/// Folder with the sockets at which endpoints meet.
#[must_use]
pub fn meeting_places() -> PathBuf {
    Path::new(RUN).join("connect")
}

/// Where the endpoint of a service can be reached by others.
#[must_use]
pub fn meeting_place(service: &Id) -> PathBuf {
    meeting_places().join(format!("{service}.sock"))
}

/// Folder with the sockets of the supervisors, for root only.
#[must_use]
pub fn supervisors() -> PathBuf {
    Path::new(RUN).join("supervisors")
}

/// A service of this server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Service {
    /// Starts the others and runs the helper with root rights.
    Host,
    /// Talks to administrators and decides about their orders.
    Api,
    /// Writes the audit.
    Audit,
    /// Issues identities to runs of Cubes.
    Issuer,
    /// Confirms accounts and trusted keys.
    Local,
    /// Talks to the key management service.
    Keys,
    /// Shows the web interface and passes on what browsers send.
    Web,
}

impl Service {
    /// The services that `qf-host` starts.
    pub const STARTED: [Self; 6] = [
        Self::Audit,
        Self::Issuer,
        Self::Local,
        Self::Keys,
        Self::Api,
        Self::Web,
    ];

    /// Name of the program.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Host => "qf-host",
            Self::Api => "qf-api",
            Self::Audit => "qf-audit",
            Self::Issuer => "qf-issuer",
            Self::Local => "qf-local",
            Self::Keys => "qf-keys",
            Self::Web => "qf-web",
        }
    }

    /// User and group number. They have no entry in `/etc/passwd`: nobody can
    /// sign in with them, and nothing has to be removed later.
    #[must_use]
    pub const fn user(self) -> u32 {
        match self {
            Self::Host => 0,
            Self::Api => FIRST_USER + 1,
            Self::Audit => FIRST_USER + 2,
            Self::Issuer => FIRST_USER + 3,
            Self::Local => FIRST_USER + 4,
            Self::Keys => FIRST_USER + 5,
            Self::Web => FIRST_USER + 6,
        }
    }

    /// Where it listens.
    #[must_use]
    pub fn socket(self) -> PathBuf {
        Path::new(RUN).join(format!("{}.sock", self.short()))
    }

    /// The folder only this service can open, if it keeps anything.
    #[must_use]
    pub fn data(self) -> Option<PathBuf> {
        match self {
            Self::Host | Self::Api | Self::Keys | Self::Web => None,
            Self::Audit | Self::Issuer | Self::Local => Some(Path::new(DATA).join(self.short())),
        }
    }

    /// How long a caller waits for an answer. Stopping a Cube may take as long
    /// as its manifest says, so `qf-host` gets all the time it needs.
    pub(crate) const fn patience(self) -> Option<Duration> {
        match self {
            Self::Host => None,
            // Up to four connections to another computer.
            Self::Keys => Some(Duration::from_secs(90)),
            _ => Some(Duration::from_secs(30)),
        }
    }

    fn short(self) -> &'static str {
        self.name().trim_start_matches("qf-")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_numbers_never_overlap() {
        let last = FIRST_CUBE_USER + (CUBE_LIMIT - 1) * CUBE_USERS;
        let (one, two) = (endpoint_user(FIRST_CUBE_USER), endpoint_user(last));
        assert!(one != two && is_endpoint(one) && is_endpoint(two));
        assert!(is_endpoint(GATEWAY) && two < GATEWAY);
        assert!(last + CUBE_USERS <= FIRST_USER);
        for user in [0, FIRST_CUBE_USER, last, ENDPOINTS, FIRST_USER] {
            assert!(!is_endpoint(user));
        }
        for service in Service::STARTED {
            assert!(!is_endpoint(service.user()) && service.user() != ENDPOINTS);
            assert!(service.user() < ALERTS);
        }
    }
}
