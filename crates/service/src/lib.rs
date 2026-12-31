//! How the services of one server run and talk to each other.
//!
//! The service `qf-host` is the only one with root rights that keeps running.
//! It starts the others, each with a user number of its own, and hands every
//! one its socket. A service only answers the user numbers it is meant for;
//! the kernel vouches for the number, no password is involved.

mod call;
mod clock;
mod disk;
mod own;
mod place;
mod process;
mod serve;

pub use call::{Errand, Report, call, call_and_wait};
pub use clock::{boot, uptime};
pub use disk::store;
pub use own::{claim, discard, is_own};
pub use place::{
    ALERTS, CERTIFICATES, CUBE_LIMIT, CUBE_USERS, DATA, ENDPOINTS, FIRST_CUBE_USER, GATEWAY,
    IMAGES, RUN, Service, WEB_CERTIFICATE, closing, endpoint_user, is_endpoint, meeting_place,
    meeting_places, supervisors,
};
pub use process::enter;
pub use serve::{answer, serve};
