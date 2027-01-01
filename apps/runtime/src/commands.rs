//! Commands that a person runs in a running Cube.

use qf_runtime::{
    Wish, attend_command, cancel_command, order_command, preview_cancel_command, preview_command,
    recorded_commands, revision,
};
use qf_types::{ErrorCode, Failure, OrFail};

use crate::{cube, input};

/// Names the run that an order is about.
pub fn base(words: &[&str]) -> Result<String, Failure> {
    match words {
        [_, name, ..] => revision(&cube(name)?),
        _ => Err(crate::unknown()),
    }
}

/// Says what an order would do.
pub fn check(words: &[&str]) -> Result<String, Failure> {
    match words {
        ["command-run", name, _, seconds] => {
            preview_command(&cube(name)?, &Wish::parse(&input()?, seconds)?)
        }
        ["command-cancel", name] => preview_cancel_command(&cube(name)?),
        _ => Err(crate::unknown()),
    }
}

/// Carries it out.
pub fn run(words: &[&str]) -> Result<String, Failure> {
    match words {
        ["command-run", name, by, seconds] => {
            order_command(&cube(name)?, by, &Wish::parse(&input()?, seconds)?)
        }
        ["command-cancel", name] => cancel_command(&cube(name)?),
        ["commands", name, last] => {
            let last = last
                .parse()
                .or_fail(ErrorCode::Invalid, "number of lines")?;
            recorded_commands(&cube(name)?, last)
        }
        _ => Err(crate::unknown()),
    }
}

/// Accompanies a command, in a process of its own.
pub fn attend(name: &str, by: &str, seconds: &str) -> Result<(), Failure> {
    attend_command(&cube(name)?, by, &Wish::parse(&input()?, seconds)?)
}
