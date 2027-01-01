//! Commands about the logs of the server.

use qf_protocol::{Order, ServerOrder};

use crate::command::{Action, Draft, unknown};
use crate::upkeep::plain;

const EXAMPLE: &str = "qf log forward https://logs.example.org/v1/logs --what audit,output --token";

/// Another server that gets logs. Files and passwords are still missing.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Forwarding {
    /// Its address.
    pub address: String,
    /// `otlp` or `lines`.
    pub form: String,
    /// Name there.
    pub account: String,
    /// Whether it asks for a token.
    pub token: bool,
    /// File with its certificate.
    pub certificate: Option<String>,
    /// Whether it gets the audit.
    pub audit: bool,
    /// Whether it gets the output of Cubes.
    pub output: bool,
}

/// Everything about logs.
pub fn log(words: &[&str]) -> Action {
    let order = match words {
        ["move", "--to", to] => {
            return plain(Order::MoveLogs {
                to: (*to).to_owned(),
            });
        }
        ["keep", days] => ServerOrder::KeepLogs {
            days: (*days).to_owned(),
        },
        ["forward", "off"] => ServerOrder::EndForwarding {},
        ["test"] => ServerOrder::TestForwarding {},
        ["forward", address, rest @ ..] => return forward(address, rest),
        _ => return unknown(),
    };
    plain(Order::Server(order))
}

fn forward(address: &str, mut rest: &[&str]) -> Action {
    let mut to = Forwarding {
        address: address.to_owned(),
        form: "otlp".to_owned(),
        audit: true,
        ..Forwarding::default()
    };
    while let [option, after @ ..] = rest {
        rest = match (*option, after) {
            ("--token", after) => {
                to.token = true;
                after
            }
            ("--form", [value, after @ ..]) => {
                (*value).clone_into(&mut to.form);
                after
            }
            ("--account", [value, after @ ..]) => {
                (*value).clone_into(&mut to.account);
                after
            }
            ("--certificate", [value, after @ ..]) => {
                to.certificate = Some((*value).to_owned());
                after
            }
            ("--what", [value, after @ ..]) if value.split(',').all(is_known) => {
                to.audit = value.split(',').any(|what| what == "audit");
                to.output = value.split(',').any(|what| what == "output");
                after
            }
            _ => return Action::Refuse(format!("please give, for example:\n  {EXAMPLE}")),
        };
    }
    Action::Change(Draft::ForwardLogs(to))
}

fn is_known(what: &str) -> bool {
    matches!(what, "audit" | "output")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_come_in_any_order() {
        let words = ["forward", "https://a/", "--token", "--what", "output"];
        let Action::Change(Draft::ForwardLogs(to)) = log(&words) else {
            panic!("not understood");
        };
        assert!(to.token && to.output && !to.audit);
        assert_eq!(to.form, "otlp");
        let wrong = ["forward", "https://a/", "--what", "everything"];
        assert!(matches!(log(&wrong), Action::Refuse(_)));
        assert!(matches!(log(&["keep", "400"]), Action::Change(_)));
    }
}
