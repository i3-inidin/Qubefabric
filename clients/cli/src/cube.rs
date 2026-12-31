//! Commands about one Cube.

use qf_protocol::{Command, Order};
use qf_types::Id;

use crate::command::{Action, Draft, options, unknown};
use crate::upkeep::plain;

const START_EXAMPLE: &str = "qf cube start web --manifest web.json --images images/web";
const UPDATE_EXAMPLE: &str = "qf cube update web --manifest web.json --images images/web-2";

/// Starts, stops and looks.
pub fn cube(words: &[&str]) -> Action {
    let (name, action) = match words {
        ["start", name, rest @ ..] => {
            let values = match options(rest, ["--manifest", "--images"], START_EXAMPLE) {
                Ok(values) => values,
                Err(text) => return Action::Refuse(text),
            };
            let [manifest, images] = values;
            let cube = (*name).to_owned();
            let draft = Draft::Start {
                cube,
                manifest,
                images,
            };
            (name, Action::Change(draft))
        }
        ["update", name, rest @ ..] => {
            let [manifest, images] = match options(rest, ["--manifest", "--images"], UPDATE_EXAMPLE)
            {
                Ok(values) => values,
                Err(text) => return Action::Refuse(text),
            };
            let cube = (*name).to_owned();
            let draft = Draft::Update {
                cube,
                manifest,
                images,
            };
            (name, Action::Change(draft))
        }
        ["back", name] => {
            let cube = (*name).to_owned();
            (name, plain(Order::RevertCube { cube }))
        }
        ["remove", name] => {
            let cube = (*name).to_owned();
            (name, plain(Order::RemoveCube { cube }))
        }
        ["status", name] => {
            let cube = (*name).to_owned();
            (name, Action::Ask(Command::Status { cube }))
        }
        ["manifest", name] => {
            let cube = (*name).to_owned();
            (name, Action::Ask(Command::Manifest { cube }))
        }
        ["log", name] => (name, log(name, "100")),
        ["log", name, "--last", count] => (name, log(name, count)),
        ["stop", name] => {
            let cube = (*name).to_owned();
            (name, Action::Change(Draft::Stop { cube }))
        }
        ["stop", name, "--force"] => {
            let cube = (*name).to_owned();
            (name, Action::Change(Draft::ForceEnd { cube }))
        }
        _ => return unknown(),
    };
    match Id::parse(name) {
        Ok(_) => action,
        Err(reason) => Action::Refuse(format!("invalid Cube name: {reason}")),
    }
}

fn log(cube: &str, count: &str) -> Action {
    count.parse().map_or_else(
        |_| Action::Refuse("the count must be a number".to_owned()),
        |last| {
            let cube = cube.to_owned();
            let find = String::new();
            Action::Ask(Command::Output { cube, last, find })
        },
    )
}
