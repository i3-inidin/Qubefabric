//! Commands about one Cube.

use qf_protocol::{CareOrder, Command, Order};
use qf_types::Id;

use crate::care::{care, order};
use crate::command::{Action, Draft, options, unknown};
use crate::upkeep::plain;

const START_EXAMPLE: &str = "qf cube start web --manifest web.json --images images/web";
const UPDATE_EXAMPLE: &str = "qf cube update web --manifest web.json --images images/web-2";

const RUN_EXAMPLE: &str = "qf cube run web --seconds 60 -- ls -l /etc";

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
        [
            measure @ ("limit" | "separate" | "isolate"),
            name,
            reason @ ..,
        ] => {
            let order = Order::ConfineCube {
                cube: (*name).to_owned(),
                measure: (*measure).to_owned(),
                reason: reason.join(" "),
            };
            (name, plain(order))
        }
        ["release", name] => {
            let cube = (*name).to_owned();
            (name, plain(Order::ReleaseCube { cube }))
        }
        ["care", name, rest @ ..] => (name, care(name, rest)),
        ["newest", name] => {
            let cube = (*name).to_owned();
            (name, order(CareOrder::InstallNewest { cube }))
        }
        ["known", name] => {
            let cube = (*name).to_owned();
            (name, order(CareOrder::NoteFindings { cube }))
        }
        ["log", name, rest @ ..] => (name, log(name, rest)),
        ["run", name, "--cancel"] => {
            let cube = (*name).to_owned();
            (name, plain(Order::CancelCommand { cube }))
        }
        ["run", name, "--seconds", seconds, "--", command @ ..] => {
            (name, run(name, seconds, command))
        }
        ["run", name, "--", command @ ..] => (name, run(name, "60", command)),
        ["run", ..] => return Action::Refuse(format!("For example:\n  {RUN_EXAMPLE}")),
        ["commands", name] => {
            let cube = (*name).to_owned();
            (name, Action::Ask(Command::Commands { cube, last: 200 }))
        }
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

fn run(cube: &str, seconds: &str, command: &[&str]) -> Action {
    if command.is_empty() {
        return Action::Refuse(format!("For example:\n  {RUN_EXAMPLE}"));
    }
    plain(Order::RunCommand {
        cube: cube.to_owned(),
        command: command.iter().map(|&word| word.to_owned()).collect(),
        seconds: seconds.to_owned(),
    })
}

fn log(cube: &str, rest: &[&str]) -> Action {
    let (mut count, mut find) = ("100", "");
    for pair in rest.chunks(2) {
        match pair {
            ["--last", number] => count = number,
            ["--find", text] => find = text,
            _ => return unknown(),
        }
    }
    count.parse().map_or_else(
        |_| Action::Refuse("the count must be a number".to_owned()),
        |last| {
            let cube = cube.to_owned();
            let find = find.to_owned();
            Action::Ask(Command::Output { cube, last, find })
        },
    )
}
