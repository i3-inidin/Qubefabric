//! What two endpoints say to each other inside of the channel before data flows.

use std::os::fd::AsFd;
use std::time::{Duration, Instant};

use qf_crypto::{Channel, Step};
use qf_types::{ErrorCode, Failure, OrFail};
use rustix::event::PollFlags;
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::Stop;

/// Everything must be settled within this time.
const PATIENCE: Duration = Duration::from_secs(10);
/// Two passes with keys and signatures fit easily.
const LIMIT: usize = 64 * 1024;

/// Exchanges single documents: four bytes with the length, then JSON.
pub(crate) struct Line<'a> {
    pub(crate) channel: Channel,
    stop: &'a Stop,
    deadline: Instant,
}

impl<'a> Line<'a> {
    pub(crate) fn new(channel: Channel, stop: &'a Stop) -> Self {
        Self {
            channel,
            stop,
            deadline: Instant::now() + PATIENCE,
        }
    }

    /// Agrees on keys first.
    pub(crate) fn greet(channel: Channel, stop: &'a Stop) -> Result<Self, Failure> {
        let mut line = Self::new(channel, stop);
        line.repeat(Channel::greet)?;
        Ok(line)
    }

    /// Gives the other side more time from now on.
    pub(crate) fn wait_for(mut self, time: Duration) -> Self {
        self.deadline = Instant::now() + time;
        self
    }

    /// Repeats a step until it is done.
    fn repeat(
        &mut self,
        mut step: impl FnMut(&mut Channel) -> Result<Step, Failure>,
    ) -> Result<usize, Failure> {
        loop {
            let flags = match step(&mut self.channel)? {
                Step::Done(count) => return Ok(count),
                Step::End => {
                    let text = "the other endpoint ended the connection";
                    return Err(Failure::new(ErrorCode::Unavailable, text));
                }
                Step::NeedsInput => PollFlags::IN,
                Step::NeedsRoom => PollFlags::OUT,
            };
            let files = [(self.channel.socket() as &dyn AsFd, flags)];
            self.stop.wait(&files, Some(self.deadline))?;
            if self.stop.is_given() {
                return Err(Failure::new(ErrorCode::Denied, "the permission has ended"));
            }
        }
    }

    pub(crate) fn send<T: Serialize>(&mut self, value: &T) -> Result<(), Failure> {
        let what = "greeting";
        let body = serde_json::to_vec(value).or_fail(ErrorCode::Invalid, what)?;
        let length = u32::try_from(body.len()).or_fail(ErrorCode::Invalid, what)?;
        let mut data = length.to_be_bytes().to_vec();
        data.extend(body);
        let mut sent = 0;
        while sent < data.len() {
            sent += self.repeat(|channel| channel.write(&data[sent..]))?;
        }
        Ok(())
    }

    pub(crate) fn receive<T: DeserializeOwned>(&mut self) -> Result<T, Failure> {
        let mut length = [0; 4];
        self.fill(&mut length)?;
        let length = usize::try_from(u32::from_be_bytes(length)).unwrap_or(usize::MAX);
        if length > LIMIT {
            return Err(Failure::new(ErrorCode::Invalid, "greeting: too long"));
        }
        let mut body = vec![0; length];
        self.fill(&mut body)?;
        serde_json::from_slice(&body).or_fail(ErrorCode::Invalid, "greeting")
    }

    /// Reads exactly this much. What follows is data and stays in the channel.
    fn fill(&mut self, buffer: &mut [u8]) -> Result<(), Failure> {
        let mut filled = 0;
        while filled < buffer.len() {
            filled += self.repeat(|channel| channel.read(&mut buffer[filled..]))?;
        }
        Ok(())
    }
}
