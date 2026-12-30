//! Commands about updates and the maintenance window.

use qf_protocol::{Command, Order};
use qf_types::Id;

use crate::command::{Action, Draft, unknown};

/// An order that needs no files.
pub const fn plain(order: Order) -> Action {
    Action::Change(Draft::Plain(order))
}

/// Updates that are under way.
pub fn update(words: &[&str]) -> Action {
    let (what, whom) = match words {
        ["list"] => return Action::Ask(Command::Updates),
        [what, whom] => (*what, *whom),
        _ => return unknown(),
    };
    let cube = match (whom, Id::parse(whom)) {
        ("--server", _) => None,
        (_, Ok(_)) => Some(whom.to_owned()),
        (_, Err(reason)) => return Action::Refuse(format!("invalid Cube name: {reason}")),
    };
    plain(match what {
        "force" => Order::ForceUpdate { cube },
        "cancel" => Order::CancelUpdate { cube },
        "continue" => Order::ContinueUpdate { cube },
        _ => return unknown(),
    })
}

/// When updates may begin.
pub fn window(words: &[&str]) -> Action {
    let set = |times: &str, ask| {
        let times = times.to_owned();
        plain(Order::SetWindow { times, ask })
    };
    match words {
        ["set", times] => set(times, false),
        ["set", times, "--ask-at-end"] => set(times, true),
        ["clear"] => plain(Order::ClearWindow),
        _ => unknown(),
    }
}
