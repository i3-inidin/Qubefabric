//! The screen, keyboard and pointer of a virtual machine.
//!
//! QEMU offers a way to control it in the file system of its Cube. Whoever has taken
//! over the Cube could put something else there. So nothing outside of the Cube is ever
//! opened, and whatever comes from there is only data.

use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::thread::sleep;
use std::time::{Duration, Instant};

use qf_types::{ErrorCode, Failure, OrFail};
use rustix::fs::{FileType, Mode, OFlags, ResolveFlags, fstat, open, openat2};
use serde::Deserialize;
use serde_json::{Value, json};

use super::PLACE;
use super::picture::{Changes, Picture};
use crate::cube::Cube;
use crate::quarantine::refuse_isolated;
use crate::record::Record;
use crate::status::{Observed, observe};

const WHAT: &str = "the machine does not answer";
const PATIENCE: Duration = Duration::from_secs(5);
/// Largest picture of a screen. The graphics card has no memory for more.
const LARGEST: u64 = 16 * 1024 * 1024;
/// So long somebody waits for a change on the screen, and looks again that often.
const WATCH: Duration = Duration::from_secs(4);
const GLANCE: Duration = Duration::from_millis(40);
/// Longest answer of QEMU.
const LONGEST: u64 = 64 * 1024;
/// Most keys and movements at a time.
const MOST: usize = 256;
/// The keyboard of a machine has room for a few keys, and drops the others. If that is
/// the end of a key, it stays pressed. The machine needs some time to fetch them.
const AT_ONCE: usize = 6;
const PACE: Duration = Duration::from_millis(12);
/// The screen is this wide and high for the pointer.
const SCALE: f64 = 32767.0;

/// Something that a person does.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, untagged)]
enum Act {
    /// Presses a key, or lets go of it. Its name is one of QEMU.
    Key { key: String, down: bool },
    /// The same with a button of the mouse.
    Button { button: String, down: bool },
    /// Points to a place on the screen, each between 0 and 1.
    Point { x: f64, y: f64 },
}

impl Act {
    fn events(&self) -> Option<Vec<Value>> {
        let is_name = |name: &str| {
            let known = |byte: u8| byte.is_ascii_lowercase() || b"0123456789_-".contains(&byte);
            (1..=32).contains(&name.len()) && name.bytes().all(known)
        };
        Some(match self {
            Self::Key { key, down } if is_name(key) => vec![json!({
                "type": "key",
                "data": { "down": down, "key": { "type": "qcode", "data": key } },
            })],
            Self::Button { button, down } if is_name(button) => vec![json!({
                "type": "btn",
                "data": { "down": down, "button": button },
            })],
            Self::Point { x, y } => {
                let axis = |axis: &str, place: f64| {
                    let value = (place.clamp(0.0, 1.0) * SCALE) as i64;
                    json!({ "type": "abs", "data": { "axis": axis, "value": value } })
                };
                vec![axis("x", *x), axis("y", *y)]
            }
            _ => return None,
        })
    }
}

/// What has changed on the screen for somebody who has seen `seen`. If they want to
/// `wait`, the answer comes as soon as something changes, or after a few seconds.
///
/// # Errors
///
/// Fails if the Cube is no machine, or if it is not running.
pub fn screen(cube: &Cube, seen: &str, wait: bool) -> Result<Changes, Failure> {
    let end = Instant::now() + if wait { WATCH } else { Duration::ZERO };
    loop {
        // In the meantime, others can use the way to the machine.
        let data = look(cube)?;
        let picture = Picture::read(&data);
        let picture = picture.ok_or_else(|| Failure::new(ErrorCode::Invalid, WHAT))?;
        let changes = picture.changes(seen)?;
        if !changes.parts.is_empty() || Instant::now() >= end {
            return Ok(changes);
        }
        sleep(GLANCE);
    }
}

fn look(cube: &Cube) -> Result<Vec<u8>, Failure> {
    let mut way = Way::open(cube)?;
    let file = format!("{PLACE}/screen.ppm");
    way.say("screendump", &json!({ "filename": file }))?;
    let picture = way.find("screen.ppm", OFlags::RDONLY | OFlags::NONBLOCK)?;
    let about = fstat(&picture).or_fail(ErrorCode::Unavailable, WHAT)?;
    if FileType::from_raw_mode(about.st_mode) != FileType::RegularFile {
        return Err(Failure::new(ErrorCode::Invalid, WHAT));
    }
    let mut data = Vec::new();
    let read = File::from(picture).take(LARGEST + 1).read_to_end(&mut data);
    read.or_fail(ErrorCode::Unavailable, WHAT)?;
    if data.len() as u64 > LARGEST {
        let text = "the picture of its screen is too large. A smaller resolution helps";
        return Err(Failure::new(ErrorCode::Exhausted, text));
    }
    Ok(data)
}

/// Does what a person does at the keyboard and with the mouse, given as JSON.
///
/// # Errors
///
/// Fails if there is no such key, or like [`screen`].
pub fn press(cube: &Cube, acts: &[u8]) -> Result<(), Failure> {
    let acts: Vec<Act> = serde_json::from_slice(acts).or_fail(ErrorCode::Invalid, "input")?;
    if acts.len() > MOST {
        return Err(Failure::new(
            ErrorCode::Invalid,
            "this is too much at a time",
        ));
    }
    let mut way = Way::open(cube)?;
    let mut pressed = 0;
    for act in &acts {
        if !matches!(act, Act::Point { .. }) {
            if pressed >= AT_ONCE {
                sleep(PACE);
            }
            pressed += 1;
        }
        let events = act.events();
        let events = events.ok_or_else(|| Failure::new(ErrorCode::Invalid, "no such key"))?;
        way.say("input-send-event", &json!({ "events": events }))?;
    }
    Ok(())
}

/// The connection to QEMU. It serves one at a time, others wait.
struct Way {
    stream: BufReader<UnixStream>,
    /// The file system of the Cube.
    root: OwnedFd,
    deadline: Instant,
}

impl Way {
    fn open(cube: &Cube) -> Result<Self, Failure> {
        refuse_isolated(cube)?;
        let name = cube.name();
        let off = || {
            let text = format!("cube {name} is no virtual machine that is running");
            Failure::new(ErrorCode::Conflict, text)
        };
        let record = Record::load(cube)?.ok_or_else(off)?;
        let Observed::Alive { pid, .. } = observe(cube, &record)? else {
            return Err(off());
        };
        let root = format!("/proc/{pid}/root");
        let flags = OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC;
        let root = open(root, flags, Mode::empty()).map_err(|_| off())?;
        let socket = find(&root, "control", OFlags::PATH).map_err(|_| off())?;
        // Still the same one, whatever happens to its name in the meantime.
        let place = format!("/proc/self/fd/{}", socket.as_raw_fd());
        let stream = UnixStream::connect(place).map_err(|_| off())?;
        stream
            .set_read_timeout(Some(PATIENCE))
            .and_then(|()| stream.set_write_timeout(Some(PATIENCE)))
            .or_fail(ErrorCode::Unavailable, WHAT)?;
        let mut way = Self {
            stream: BufReader::new(stream),
            root,
            deadline: Instant::now() + PATIENCE,
        };
        way.hear()?;
        way.say("qmp_capabilities", &json!({}))?;
        Ok(way)
    }

    fn find(&self, name: &str, flags: OFlags) -> Result<OwnedFd, Failure> {
        find(&self.root, name, flags).or_fail(ErrorCode::Unavailable, WHAT)
    }

    /// Gives an order and waits until it is done.
    fn say(&mut self, order: &str, arguments: &Value) -> Result<(), Failure> {
        let line = json!({ "execute": order, "arguments": arguments });
        let sent = self
            .stream
            .get_mut()
            .write_all(format!("{line}\n").as_bytes());
        sent.or_fail(ErrorCode::Unavailable, WHAT)?;
        loop {
            let answer = self.hear()?;
            if answer.get("return").is_some() {
                return Ok(());
            }
            if let Some(error) = answer.get("error") {
                let reason = error["desc"].as_str().unwrap_or("for no reason");
                let reason = qf_types::printable(reason);
                let text = format!("the machine has refused that: {reason}");
                return Err(Failure::new(ErrorCode::Invalid, text));
            }
            // Anything else is news about the machine.
        }
    }

    fn hear(&mut self) -> Result<Value, Failure> {
        if Instant::now() > self.deadline {
            return Err(Failure::new(ErrorCode::Unavailable, WHAT));
        }
        let mut line = Vec::new();
        let read = (&mut self.stream)
            .take(LONGEST)
            .read_until(b'\n', &mut line);
        read.or_fail(ErrorCode::Unavailable, WHAT)?;
        serde_json::from_slice(&line).or_fail(ErrorCode::Unavailable, WHAT)
    }
}

/// Opens something in the folder for QEMU. Links never lead out of the Cube.
fn find(root: &OwnedFd, name: &str, flags: OFlags) -> rustix::io::Result<OwnedFd> {
    let place = PLACE.trim_start_matches('/');
    openat2(
        root,
        format!("{place}/{name}"),
        flags | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
        ResolveFlags::IN_ROOT | ResolveFlags::NO_SYMLINKS | ResolveFlags::NO_MAGICLINKS,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_person_does_is_translated() {
        let acts = |text: &str| serde_json::from_str::<Vec<Act>>(text).unwrap();
        let all =
            acts(r#"[{"key":"ret","down":true},{"button":"left","down":false},{"x":1,"y":0.5}]"#);
        let events: Vec<Vec<Value>> = all.iter().filter_map(Act::events).collect();
        assert_eq!(events[0][0]["data"]["key"]["data"], "ret");
        assert_eq!(events[1][0]["data"]["button"], "left");
        assert_eq!(events[2][0]["data"]["value"], 32767);
        assert_eq!(events[2][1]["data"]["value"], 16383);
        assert!(
            acts(r#"[{"key":"Ret\"","down":true}]"#)[0]
                .events()
                .is_none()
        );
    }
}
