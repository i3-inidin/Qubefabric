//! Commands about the server itself.

use qf_protocol::{Command, Order, ServerOrder};

use crate::command::{Action, unknown};
use crate::upkeep::plain;

/// Shows its state, or changes its software.
pub fn machine(words: &[&str]) -> Action {
    let order = match words {
        [] => return Action::Ask(Command::Server),
        ["restart"] => return plain(Order::RestartServer),
        ["look"] => ServerOrder::LookForSoftware {},
        ["update", commit] => ServerOrder::UpdateQubefabric {
            commit: (*commit).to_owned(),
        },
        ["back"] => ServerOrder::ReturnQubefabric {},
        ["packages"] => ServerOrder::InstallPackages {},
        ["cancel"] => ServerOrder::CancelSoftware {},
        ["daily", "--qubefabric", qubefabric, "--packages", packages] => {
            ServerOrder::SetSoftwarePlan {
                qubefabric: (*qubefabric).to_owned(),
                packages: (*packages).to_owned(),
            }
        }
        _ => return unknown(),
    };
    plain(Order::Server(order))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::decide;

    #[test]
    fn every_change_goes_through_a_preview() {
        for line in [
            "server look",
            "server update 0123456789",
            "server back",
            "server packages",
            "server cancel",
            "server daily --qubefabric tell --packages install",
            "server restart",
        ] {
            let words: Vec<String> = line.split(' ').map(str::to_owned).collect();
            assert!(matches!(decide(&words), Action::Change(_)), "{line}");
        }
    }
}
