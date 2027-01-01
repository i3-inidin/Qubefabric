//! From when on something counts as a problem.

use qf_types::{ErrorCode, Failure, OrFail};
use serde::{Deserialize, Serialize};

use super::{WHAT, file, write};
use crate::care::load;

const MINUTE: u64 = 60;
const HOUR: u64 = 60 * MINUTE;

/// Limits in percent, and times. A limit of 0 means that nobody looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Rules {
    /// The disk of the server.
    pub(super) disk: u64,
    /// Its memory.
    pub(super) memory: u64,
    /// All of its processors.
    pub(super) processor: u64,
    /// The memory of a Cube, compared with what it may use.
    pub(super) cube_memory: u64,
    /// What is over sooner is not worth a message. In minutes.
    after: u64,
    /// Whoever has missed the first message gets another one. In hours, 0 for never.
    again: u64,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            disk: 90,
            memory: 0,
            processor: 0,
            cube_memory: 0,
            after: 1,
            again: 24,
        }
    }
}

impl Rules {
    pub(super) fn load() -> Result<Self, Failure> {
        Ok(load(&file("rules.json"))?.unwrap_or_default())
    }

    /// Reads them in the order of the fields, with `off` for 0.
    pub(super) fn parse(words: &[&str]) -> Result<Self, Failure> {
        let refuse = || {
            let text = "please give limits from 1 to 99 percent or off, minutes from 1 to 1440, \
                        and hours from 1 to 720 or off";
            Failure::new(ErrorCode::Invalid, text)
        };
        let number = |text: &str, most: u64| match text {
            "off" => Ok(0),
            text => {
                let number = text.parse().ok();
                number
                    .filter(|number| (1..=most).contains(number))
                    .ok_or_else(refuse)
            }
        };
        let [disk, memory, processor, cube_memory, after, again] = words else {
            return Err(refuse());
        };
        let rules = Self {
            disk: number(disk, 99)?,
            memory: number(memory, 99)?,
            processor: number(processor, 99)?,
            cube_memory: number(cube_memory, 99)?,
            after: number(after, 1440)?,
            again: number(again, 720)?,
        };
        if rules.after == 0 {
            return Err(refuse());
        }
        Ok(rules)
    }

    pub(super) fn save(&self) -> Result<(), Failure> {
        super::target::prepare().or_fail(ErrorCode::Unavailable, WHAT)?;
        write("rules.json", self)
    }

    /// In seconds.
    pub(super) const fn patience(&self) -> u64 {
        self.after * MINUTE
    }

    /// In seconds.
    pub(super) const fn again(&self) -> u64 {
        if self.again == 0 {
            return u64::MAX;
        }
        self.again * HOUR
    }

    /// For people.
    pub(super) fn describe(&self) -> String {
        let limit = |number: u64| match number {
            0 => "nobody looks".to_owned(),
            number => format!("from {number} %"),
        };
        let again = match self.again {
            0 => "once only".to_owned(),
            hours => format!("again every {hours} h until it is over"),
        };
        format!(
            "Disk      of the server: {}\n\
             Memory    of the server: {}\n\
             Processor of the server: {}\n\
             Cubes     memory compared with what each may use: {}\n\
             Told      after {} min, {again}",
            limit(self.disk),
            limit(self.memory),
            limit(self.processor),
            limit(self.cube_memory),
            self.after
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_make_sense() {
        let rules = Rules::parse(&["80", "off", "95", "90", "5", "off"]).unwrap();
        assert_eq!((rules.disk, rules.memory), (80, 0));
        assert_eq!((rules.patience(), rules.again()), (300, u64::MAX));
        for words in [
            ["100", "off", "off", "off", "1", "24"],
            ["0", "off", "off", "off", "1", "24"],
            ["90", "off", "off", "off", "off", "24"],
            ["90", "off", "off", "off", "1", "many"],
        ] {
            assert!(Rules::parse(&words).is_err(), "{words:?}");
        }
    }
}
