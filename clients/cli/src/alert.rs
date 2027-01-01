//! Commands about alerts.

use qf_protocol::{Command, Order, ServerOrder};

use crate::command::{Action, Draft, unknown};
use crate::upkeep::plain;

const EXAMPLE: &str = "qf alert set https://hooks.example.org/...\n  \
    qf alert set smtps://mail.example.org --from server@example.org --to kim@example.org";
const RULES: &str = "qf alert rules --disk 85 --cube-memory 90 --after 5 --again off";

/// Who is told when something is wrong. Files and passwords are still missing.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Receiver {
    /// Its name, empty for the first one.
    pub name: String,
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
    /// What it wants to know.
    pub topics: String,
}

/// Everything about alerts.
pub fn alert(words: &[&str]) -> Action {
    match words {
        ["list"] => Action::Ask(Command::Alerts),
        ["set", address, rest @ ..] if !address.starts_with("--") => set(address, rest),
        ["topics", topics, rest @ ..] => match named(rest) {
            Some(name) => Action::Change(Draft::SetAlerts(Receiver {
                name,
                topics: all(topics),
                ..Receiver::default()
            })),
            None => unknown(),
        },
        ["off", rest @ ..] => {
            named(rest).map_or_else(unknown, |name| plain(Order::ClearAlerts { name }))
        }
        ["test", rest @ ..] => {
            named(rest).map_or_else(unknown, |name| plain(Order::TestAlerts { name }))
        }
        ["rules", rest @ ..] => rules(rest),
        _ => unknown(),
    }
}

fn named(rest: &[&str]) -> Option<String> {
    match rest {
        [] => Some(String::new()),
        ["--name", name] | [name] => Some((*name).to_owned()),
        _ => None,
    }
}

fn all(topics: &str) -> String {
    let topics = if topics == "everything" { "" } else { topics };
    topics.to_owned()
}

fn set(address: &str, rest: &[&str]) -> Action {
    let mut receiver = Receiver {
        address: address.to_owned(),
        ..Receiver::default()
    };
    for pair in rest.chunks(2) {
        match pair {
            ["--name", value] => receiver.name = (*value).to_owned(),
            ["--from", value] => receiver.from = (*value).to_owned(),
            ["--to", value] => receiver.to = (*value).to_owned(),
            ["--account", value] => receiver.account = (*value).to_owned(),
            ["--certificate", value] => receiver.certificate = Some((*value).to_owned()),
            ["--topics", value] => receiver.topics = all(value),
            _ => return Action::Refuse(format!("please give, for example:\n  {EXAMPLE}")),
        }
    }
    Action::Change(Draft::SetAlerts(receiver))
}

fn rules(rest: &[&str]) -> Action {
    let mut values = ["90", "off", "off", "off", "1", "24"];
    for pair in rest.chunks(2) {
        let options = [
            "--disk",
            "--memory",
            "--processor",
            "--cube-memory",
            "--after",
            "--again",
        ];
        let place = match pair {
            [option, _] => options.iter().position(|known| known == option),
            _ => None,
        };
        match (place, pair) {
            (Some(place), [_, value]) => values[place] = value,
            _ => return Action::Refuse(format!("please give, for example:\n  {RULES}")),
        }
    }
    let [disk, memory, processor, cube_memory, after, again] = values.map(str::to_owned);
    plain(Order::Server(ServerOrder::SetAlertRules {
        disk,
        memory,
        processor,
        cube_memory,
        after,
        again,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_missing_gets_the_usual_value() {
        let Action::Change(Draft::Plain(Order::Server(ServerOrder::SetAlertRules {
            disk,
            memory,
            after,
            ..
        }))) = alert(&["rules", "--memory", "80"])
        else {
            panic!("not understood");
        };
        assert_eq!(
            (disk.as_str(), memory.as_str(), after.as_str()),
            ("90", "80", "1")
        );
        assert!(matches!(alert(&["rules", "--disk"]), Action::Refuse(_)));
        assert!(matches!(
            alert(&["off", "--name", "team"]),
            Action::Change(_)
        ));
    }
}
