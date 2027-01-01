//! Commands that a person runs in a running Cube, and cutting a Cube off.

use qf_runtime::{
    Wish, attend_command, cancel_command, confine, order_command, preview_cancel_command,
    preview_command, preview_confine, preview_release, recorded_commands, release, revision,
};
use qf_types::{ErrorCode, Failure, OrFail};

use crate::{care, cube, input};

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
        ["cube-confine", name, _, measure] => {
            preview_confine(&cube(name)?, measure.parse()?, &reason()?)
        }
        ["cube-release", name] => preview_release(&cube(name)?),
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
        ["cube-confine", name, by, measure] => {
            confine(&cube(name)?, measure.parse()?, by, &reason()?)
        }
        ["cube-release", name] => {
            let cube = cube(name)?;
            care::note(&cube)?;
            release(&cube)
        }
        ["commands", name, last] => {
            let last = last
                .parse()
                .or_fail(ErrorCode::Invalid, "number of lines")?;
            recorded_commands(&cube(name)?, last)
        }
        _ => Err(crate::unknown()),
    }
}

fn reason() -> Result<String, Failure> {
    String::from_utf8(input()?).or_fail(ErrorCode::Invalid, "reason")
}

/// Accompanies a command, in a process of its own.
pub fn attend(name: &str, by: &str, seconds: &str) -> Result<(), Failure> {
    attend_command(&cube(name)?, by, &Wish::parse(&input()?, seconds)?)
}
