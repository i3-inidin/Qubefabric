//! The messages between a user interface and the server.
//!
//! One connection carries one question: the server greets with a random number,
//! the client answers with a signed [`Message`], the server ends with a
//! [`Reply`]. The random number is part of every signature, so a recorded
//! message is worthless on any other connection.

mod message;
mod transport;

pub use message::{
    Command, Greeting, Message, Order, Preview, Reply, exit, request_content, sign_in_content,
};
pub use transport::{receive, send};

/// Where the server listens.
pub const SOCKET: &str = "/run/qubefabric-prototype/api.sock";
