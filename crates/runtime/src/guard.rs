//! Stops all Cubes while the logs cannot be written, and lets them continue
//! afterwards.

use std::collections::HashMap;
use std::io::Write;
use std::sync::Arc;
use std::thread::{JoinHandle, sleep, spawn};
use std::time::Duration;

use qf_types::{Failure, Id, now};

use crate::cube::Cube;
use crate::record::Record;
use crate::room::{ENOUGH, Level, Logs, Room, Samples, halted, set_halted};
use crate::stop::halt;

const INTERVAL: Duration = Duration::from_secs(5);
/// Every how many looks something is written for a test.
const PROBE_EVERY: u32 = 6;
/// So many tests in a row must fail. A service that is just being started again
/// is no reason to stop anything.
const FAILURES: u32 = 6;

/// Watches over the logs.
pub(crate) struct Guard {
    logs: Arc<dyn Logs>,
    looks: u32,
    failures: u32,
    level: Level,
    /// Cubes that are being stopped.
    stops: HashMap<Id, JoinHandle<()>>,
}

impl Guard {
    pub(crate) fn new(logs: Arc<dyn Logs>) -> Self {
        Self {
            logs,
            looks: 0,
            failures: 0,
            level: Level::Fine,
            stops: HashMap::new(),
        }
    }

    /// Continues forever in a thread of its own.
    pub(crate) fn run(mut self) -> JoinHandle<()> {
        spawn(move || {
            loop {
                self.look();
                sleep(INTERVAL);
            }
        })
    }

    pub(crate) fn look(&mut self) {
        let now = now();
        let room = Room::of(&*self.logs, now);
        if let Ok(room) = &room {
            if let Some(settled) = room.settled {
                Samples::load(&room.folder).add(now, settled);
            }
            self.warn(room);
        }
        if self.looks.is_multiple_of(PROBE_EVERY) || self.failures > 0 {
            self.test(&room);
        }
        self.looks = self.looks.wrapping_add(1);
        match (self.reason(&room), halted()) {
            (Some(reason), None) => {
                say(&format!("all Cubes stop, {reason}"));
                if let Err(error) = set_halted(Some(&reason)) {
                    say(&format!("cannot note that all Cubes stop, {error}"));
                }
                self.logs.record("halt", &reason);
            }
            // Some distance, so that it does not go back and forth.
            (None, Some(_))
                if room.is_ok_and(|room| room.free >= ENOUGH) && set_halted(None).is_ok() =>
            {
                say("Cubes may run again");
                self.logs
                    .record("continue", "the logs can be written again");
            }
            _ => {}
        }
        if halted().is_some() {
            self.stop_all();
        }
    }

    /// Records every change for the worse.
    fn warn(&mut self, room: &Room) {
        let level = room.level();
        if level > self.level {
            say(&format!(
                "the disk with the logs fills up, {}",
                room.describe()
            ));
            self.logs.record("warn-log-disk", &room.describe());
        }
        self.level = level;
    }

    fn test(&mut self, room: &Result<Room, Failure>) {
        if room.is_ok() && self.logs.probe().is_ok() {
            self.failures = 0;
        } else {
            self.failures = self.failures.saturating_add(1);
        }
    }

    fn reason(&self, room: &Result<Room, Failure>) -> Option<String> {
        match room {
            Ok(room) if room.level() == Level::Full => Some(format!(
                "the disk with the logs is full, {}",
                room.describe()
            )),
            Err(failure) if self.failures >= FAILURES => {
                Some(format!("the logs cannot be written: {failure}"))
            }
            _ if self.failures >= FAILURES => Some("the logs cannot be written".to_owned()),
            _ => None,
        }
    }

    /// Asks every Cube to finish its work, and never does more than that.
    /// Repeated, because one may just have been starting.
    fn stop_all(&mut self) {
        self.stops.retain(|_, stop| !stop.is_finished());
        for cube in Cube::all().unwrap_or_default() {
            if self.stops.contains_key(cube.name()) {
                continue;
            }
            let name = cube.name().clone();
            let stop = spawn(move || {
                if let Ok(Some(_)) = Record::load(&cube) {
                    let _ = halt(&cube, false);
                }
            });
            self.stops.insert(name, stop);
        }
    }
}

fn say(text: &str) {
    let _ = writeln!(std::io::stderr(), "qf-runtime: {text}");
}
