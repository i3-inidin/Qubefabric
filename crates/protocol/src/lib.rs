//! The messages between a user interface and the server.
//!
//! One connection carries one question: the server greets with a random number,
//! the client answers with a signed [`Message`], the server ends with a
//! [`Reply`]. The random number is part of every signature, so a recorded
//! message is worthless on any other connection.

mod care;
mod copies;
mod external;
mod message;
mod order;
mod proof;
mod server;
mod site;
mod transport;

pub use care::CareOrder;
pub use copies::CopyOrder;
pub use external::ExternalOrder;
pub use message::{
    Command, Greeting, Message, Reply, exit, passkey_content, request_content, sign_in_content,
};
pub use order::{Order, Preview};
pub use proof::{
    Assertion, OPEN_PORT, ORIGIN, Proof, Registration, Voucher, WEB_PORT, open_origin,
};
pub use server::ServerOrder;
pub use site::SiteOrder;
pub use transport::{receive, send};

/// Where the server listens.
pub const SOCKET: &str = "/run/qubefabric-prototype/api.sock";
