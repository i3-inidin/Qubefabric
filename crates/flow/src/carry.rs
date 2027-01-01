//! Carries data between an application and the encrypted channel.

use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::os::fd::AsFd;

use qf_crypto::{Channel, Step};
use qf_types::{ErrorCode, Failure, OrFail};
use rustix::event::PollFlags;

use crate::Stop;
use crate::dial::{doubt, trust};
use crate::pace::book;

const PART: usize = 32 * 1024;

/// How much was carried, in bytes.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Amount {
    /// From the application into the channel.
    pub sent: u64,
    /// From the channel to the application.
    pub received: u64,
}

/// One direction: data on its way, and whether more is to come.
struct Lane {
    buffer: Vec<u8>,
    start: usize,
    end: usize,
    /// The source has said that nothing more will come.
    ended: bool,
    /// The target knows that, too.
    passed_on: bool,
}

/// What a socket has to be able to do before it makes sense to try again.
struct Wanted {
    app: PollFlags,
    channel: PollFlags,
}

impl Lane {
    fn new() -> Self {
        Self {
            buffer: vec![0; PART],
            start: 0,
            end: 0,
            ended: false,
            passed_on: false,
        }
    }

    const fn is_empty(&self) -> bool {
        self.start == self.end
    }

    const fn wants_more(&self) -> bool {
        self.is_empty() && !self.ended
    }

    fn filled(&mut self, count: usize) {
        (self.start, self.end) = (0, count);
    }
}

/// Carries data in both directions until both have ended. If one application
/// ends only its own direction, the other one continues.
///
/// The result is `Denied` if the permission ended, and another failure if one
/// side broke off. The application then gets an error and cannot mistake the abort
/// for a regular end, see [`doubt`].
pub fn carry(app: TcpStream, channel: Channel, stop: &Stop) -> (Amount, Result<(), Failure>) {
    carry_after(&[], app, channel, stop)
}

/// The same, but these words go into the channel before anything else.
pub fn carry_after(
    first: &[u8],
    mut app: TcpStream,
    mut channel: Channel,
    stop: &Stop,
) -> (Amount, Result<(), Failure>) {
    let mut amount = Amount::default();
    let result = doubt(&app)
        .and_then(|()| {
            app.set_nonblocking(true)
                .or_fail(ErrorCode::Unavailable, "application")
        })
        .and_then(|()| exchange(first, &mut app, &mut channel, stop, &mut amount))
        .and_then(|()| trust(&app));
    (amount, result)
}

fn exchange(
    first: &[u8],
    app: &mut TcpStream,
    channel: &mut Channel,
    stop: &Stop,
    amount: &mut Amount,
) -> Result<(), Failure> {
    let (mut out, mut back) = (Lane::new(), Lane::new());
    let first = &first[..first.len().min(PART)];
    out.buffer[..first.len()].copy_from_slice(first);
    out.filled(first.len());
    while !(out.passed_on && back.passed_on) {
        if stop.is_given() {
            return Err(Failure::new(ErrorCode::Denied, "the permission has ended"));
        }
        let mut wanted = Wanted {
            app: PollFlags::empty(),
            channel: PollFlags::empty(),
        };
        let sent = outward(&mut out, app, channel, &mut wanted)?;
        let received = inward(&mut back, app, channel, &mut wanted)?;
        let moved = (sent.unwrap_or(0) as u64, received.unwrap_or(0) as u64);
        amount.sent += moved.0;
        amount.received += moved.1;
        if let Some(until) = book(moved.0, moved.1) {
            stop.pause(until);
        }
        if sent.is_none() && received.is_none() {
            let mut files: Vec<(&dyn AsFd, PollFlags)> = Vec::new();
            // A socket nobody wants anything from must not wake us up.
            if !wanted.app.is_empty() {
                files.push((app, wanted.app));
            }
            if !wanted.channel.is_empty() {
                files.push((channel.socket(), wanted.channel));
            }
            stop.wait(&files, None)?;
        }
    }
    Ok(())
}

/// From the application into the channel. `None` if there was nothing to do.
fn outward(
    lane: &mut Lane,
    app: &mut TcpStream,
    channel: &mut Channel,
    wanted: &mut Wanted,
) -> Result<Option<usize>, Failure> {
    let mut moved = None;
    if lane.wants_more() {
        match app.read(&mut lane.buffer) {
            Ok(0) => (lane.ended, moved) = (true, Some(0)),
            Ok(count) => {
                lane.filled(count);
                moved = Some(0);
            }
            Err(error) if passing(&error) => wanted.app |= PollFlags::IN,
            Err(error) => return Err(error).or_fail(ErrorCode::Unavailable, "application"),
        }
    }
    if !lane.is_empty() {
        let step = channel.write(&lane.buffer[lane.start..lane.end])?;
        if let Some(count) = done(step, &mut wanted.channel)? {
            lane.start += count;
            return Ok(Some(count));
        }
    } else if lane.ended && !lane.passed_on {
        let step = channel.finish()?;
        if done(step, &mut wanted.channel)?.is_some() {
            lane.passed_on = true;
            return Ok(Some(0));
        }
    }
    Ok(moved)
}

/// From the channel to the application. `None` if there was nothing to do.
fn inward(
    lane: &mut Lane,
    app: &mut TcpStream,
    channel: &mut Channel,
    wanted: &mut Wanted,
) -> Result<Option<usize>, Failure> {
    let mut moved = None;
    if lane.wants_more() {
        match channel.read(&mut lane.buffer)? {
            Step::End => (lane.ended, moved) = (true, Some(0)),
            step => {
                if let Some(count) = done(step, &mut wanted.channel)? {
                    lane.filled(count);
                    moved = Some(0);
                }
            }
        }
    }
    if !lane.is_empty() {
        match app.write(&lane.buffer[lane.start..lane.end]) {
            Ok(count) => {
                lane.start += count;
                return Ok(Some(count));
            }
            Err(error) if passing(&error) => wanted.app |= PollFlags::OUT,
            Err(error) => return Err(error).or_fail(ErrorCode::Unavailable, "application"),
        }
    } else if lane.ended && !lane.passed_on {
        app.shutdown(Shutdown::Write)
            .or_fail(ErrorCode::Unavailable, "application")?;
        lane.passed_on = true;
        return Ok(Some(0));
    }
    Ok(moved)
}

/// The number of bytes, or a note for what to wait.
pub(crate) fn done(step: Step, wanted: &mut PollFlags) -> Result<Option<usize>, Failure> {
    match step {
        Step::Done(count) => return Ok(Some(count)),
        Step::NeedsInput => *wanted |= PollFlags::IN,
        Step::NeedsRoom => *wanted |= PollFlags::OUT,
        Step::End => {
            let text = "the other endpoint ended the connection";
            return Err(Failure::new(ErrorCode::Unavailable, text));
        }
    }
    Ok(None)
}

fn passing(error: &std::io::Error) -> bool {
    matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted)
}
