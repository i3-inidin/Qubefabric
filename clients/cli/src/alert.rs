//! Commands about alerts.

use qf_protocol::{Command, Order};

use crate::command::{Action, Draft, unknown};
use crate::upkeep::plain;

const EXAMPLE: &str = "qf alert set https://hooks.example.org/...\n  \
    qf alert set smtps://mail.example.org --from server@example.org --to kim@example.org";

/// Who is told when something is wrong. Files and passwords are still missing.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Receiver {
    /// A web address or a mail server.
    pub address: String,
    /// Address of the sender.
    pub from: String,
    /// Addresses of those who get it.
    pub to: String,
    /// Name at the mail server.
    pub account: String,
    /// File with the certificate of the other side.
    pub certificate: Option<String>,
}

/// Everything about alerts.
pub fn alert(words: &[&str]) -> Action {
    match words {
        ["list"] => Action::Ask(Command::Alerts),
        ["set", address, rest @ ..] if !address.starts_with("--") => set(address, rest),
        ["off"] => plain(Order::ClearAlerts),
        ["test"] => plain(Order::TestAlerts),
        _ => unknown(),
    }
}

fn set(address: &str, rest: &[&str]) -> Action {
    let mut receiver = Receiver {
        address: address.to_owned(),
        ..Receiver::default()
    };
    for pair in rest.chunks(2) {
        match pair {
            ["--from", value] => receiver.from = (*value).to_owned(),
            ["--to", value] => receiver.to = (*value).to_owned(),
            ["--account", value] => receiver.account = (*value).to_owned(),
            ["--certificate", value] => receiver.certificate = Some((*value).to_owned()),
            _ => return Action::Refuse(format!("please give, for example:\n  {EXAMPLE}")),
        }
    }
    Action::Change(Draft::SetAlerts(receiver))
}
