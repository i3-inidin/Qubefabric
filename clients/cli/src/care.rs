//! Commands about the care for Cubes that run.

use qf_protocol::{CareOrder, Command, Order};

use crate::command::Action;
use crate::upkeep::plain;

const EXAMPLE: &str = "qf cube care web --versions install --severity high --weakness tell \
    --behavior isolate --account kim --secret registry";

/// Shows what is known about a Cube, or decides what happens by itself.
pub fn care(cube: &str, rest: &[&str]) -> Action {
    let cube = cube.to_owned();
    if rest.is_empty() {
        return Action::Ask(Command::Care { cube, data: false });
    }
    let refuse = || Action::Refuse(format!("For example:\n  {EXAMPLE}"));
    let mut values: [Option<String>; 7] = Default::default();
    for pair in rest.chunks(2) {
        let [option, value] = pair else {
            return refuse();
        };
        let place = match *option {
            "--versions" => 0,
            "--severity" => 1,
            "--weakness" => 2,
            "--behavior" => 3,
            "--attack" => 4,
            "--account" => 5,
            "--secret" => 6,
            _ => return refuse(),
        };
        values[place] = Some((*value).to_owned());
    }
    let [
        versions,
        severity,
        weakness,
        behavior,
        attack,
        account,
        secret,
    ] = values;
    plain(Order::Care(CareOrder::SetCare {
        cube,
        versions,
        severity,
        weakness,
        behavior,
        attack,
        account,
        secret,
    }))
}

/// An order of this kind.
pub fn order(order: CareOrder) -> Action {
    plain(Order::Care(order))
}
