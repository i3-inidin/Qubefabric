//! The messages between a user interface and the server.
//!
//! The server greets with a random number, the client answers with a signed
//! [`Message`], the server with a [`Reply`]. The client can go on like that. The random
//! number and that of the message are part of every signature, so a recorded message is
//! worthless on any other connection, and a second time on the same one.

mod care;
mod copies;
mod external;
mod message;
mod order;
mod proof;
mod server;
mod site;
mod space;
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
pub use space::SpaceOrder;
pub use transport::{receive, send};

/// Where the server listens.
pub const SOCKET: &str = "/run/qubefabric-prototype/api.sock";
