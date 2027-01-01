//! Commands about images and the keys that sign them.

use qf_protocol::{CareOrder, Command, Order};

use crate::care::order;
use crate::command::{Action, Draft, options, unknown};
use crate::upkeep::plain;

const SIGN_EXAMPLE: &str =
    "qf image sign images/web --key operator.pem --source docker.io/library/nginx:1.29";
const FETCH_EXAMPLE: &str =
    "qf image fetch registry.example.org/app:2 --account kim --secret registry";

/// Everything about images.
pub fn image(words: &[&str]) -> Action {
    let sign = |words: &[&str]| Action::Sign(words.iter().map(|&w| w.to_owned()).collect());
    match words {
        ["key", file] => sign(&["key", file]),
        ["sign", folder, rest @ ..] if !folder.starts_with("--") => {
            let (rest, offline) = without_offline(rest);
            let mode = if offline { "offline" } else { "online" };
            match options(&rest, ["--key", "--source"], SIGN_EXAMPLE) {
                Ok([key, source]) => sign(&["sign", folder, &key, &source, mode]),
                Err(text) => Action::Refuse(text),
            }
        }
        ["list"] => Action::Ask(Command::Images),
        ["suggest", image] => Action::Ask(Command::Suggest {
            image: (*image).to_owned(),
            name: String::new(),
        }),
        ["fetch", name, rest @ ..] if !name.starts_with("--") => fetch(name, rest),
        ["check"] => order(CareOrder::CheckImages {}),
        ["check", "--daily", time] => order(CareOrder::SetCarePlan {
            time: (*time).to_owned(),
        }),
        ["cancel"] => plain(Order::CancelFetch),
        ["accept", image] => plain(Order::AcceptImage {
            image: (*image).to_owned(),
        }),
        ["remove", image] => plain(Order::RemoveImage {
            image: (*image).to_owned(),
        }),
        ["trust", file] => Action::Change(Draft::Trust {
            file: (*file).to_owned(),
        }),
        ["distrust", key] => Action::Change(Draft::Distrust {
            key: (*key).to_owned(),
        }),
        ["trusted"] => Action::Ask(Command::TrustedKeys),
        _ => unknown(),
    }
}

fn fetch(name: &str, rest: &[&str]) -> Action {
    let (rest, offline) = without_offline(rest);
    let account = if rest.is_empty() {
        Ok([String::new(), String::new()])
    } else {
        options(&rest, ["--account", "--secret"], FETCH_EXAMPLE)
    };
    match account {
        Ok([account, secret]) => plain(Order::FetchImage {
            name: name.to_owned(),
            account,
            secret,
            offline,
        }),
        Err(text) => Action::Refuse(text),
    }
}

/// Takes `--offline` out and says whether it was there.
fn without_offline<'a>(words: &[&'a str]) -> (Vec<&'a str>, bool) {
    let rest: Vec<&str> = words
        .iter()
        .copied()
        .filter(|&word| word != "--offline")
        .collect();
    let offline = rest.len() < words.len();
    (rest, offline)
}
