//! Talks to the security chip (TPM 2.0) of the server.
//!
//! Only a few commands of the chip are needed. They are written out here, so no
//! further library gets access to it. The layout follows the "TPM 2.0 Library"
//! specification, part 3.

mod seal;

use std::fs::File;
use std::io::{Read, Write};
use std::thread::sleep;
use std::time::Duration;

use qf_types::{ErrorCode, Failure, OrFail};

pub use seal::{seal, unseal};

/// The chip as offered by the kernel to several programs at once.
pub const DEVICE: &str = "/dev/tpmrm0";
/// Stands for the owner of the server.
pub const OWNER: u32 = 0x4000_0001;

const NO_SESSIONS: u16 = 0x8001;
const SESSIONS: u16 = 0x8002;
/// The chip is busy: rate limit, self-test, retry, yielded.
const BUSY: [u32; 4] = [0x920, 0x90A, 0x922, 0x908];

/// An open connection to the chip. What was loaded into the chip through it
/// disappears together with it.
#[derive(Debug)]
pub struct Chip<D>(pub D);

impl Chip<File> {
    /// Opens the chip itself. Needs root rights.
    ///
    /// # Errors
    ///
    /// Fails if there is no chip.
    pub fn device() -> Result<Self, Failure> {
        let mut options = File::options();
        options.read(true).write(true);
        let device = options.open(DEVICE);
        device
            .map(Self)
            .or_fail(ErrorCode::Unavailable, "cannot open the security chip")
    }
}

impl<D: Read + Write> Chip<D> {
    /// Asks something that needs no permission.
    ///
    /// # Errors
    ///
    /// Fails if the chip does not answer. Its refusal is the inner error.
    pub fn ask(&mut self, command: u32, body: &[u8]) -> Result<Result<Vec<u8>, u32>, Failure> {
        self.exchange(NO_SESSIONS, command, body)
    }

    /// Orders something with an empty password.
    ///
    /// # Errors
    ///
    /// Fails if the chip refuses, for example because its owner set a password.
    pub fn order(
        &mut self,
        command: u32,
        handles: &[u32],
        parameters: &[u8],
    ) -> Result<Vec<u8>, Failure> {
        let body = with_password(handles, parameters);
        self.exchange(SESSIONS, command, &body)?.map_err(refused)
    }

    /// Sends a command and returns its answer or the code of the chip.
    fn exchange(
        &mut self,
        tag: u16,
        command: u32,
        body: &[u8],
    ) -> Result<Result<Vec<u8>, u32>, Failure> {
        let what = "the security chip does not answer";
        let mut data = tag.to_be_bytes().to_vec();
        data.extend(u32_of(10 + body.len()).to_be_bytes());
        data.extend(command.to_be_bytes());
        data.extend(body);
        for _ in 0..50 {
            self.0
                .write_all(&data)
                .or_fail(ErrorCode::Unavailable, what)?;
            // The kernel hands out one complete answer per reading.
            let mut reply = [0; 4096];
            let length = self.0.read(&mut reply);
            let length = length.or_fail(ErrorCode::Unavailable, what)?;
            let code = reply[6..10].try_into().map(u32::from_be_bytes);
            match code.or_fail(ErrorCode::Unavailable, what)? {
                0 if length >= 10 => return Ok(Ok(reply[10..length].to_vec())),
                code if BUSY.contains(&code) => sleep(Duration::from_millis(100)),
                code => return Ok(Err(code)),
            }
        }
        Err(Failure::new(
            ErrorCode::Unavailable,
            "the security chip is busy",
        ))
    }
}

/// Handles, then an empty password, then the parameters.
fn with_password(handles: &[u32], parameters: &[u8]) -> Vec<u8> {
    let mut body: Vec<u8> = handles.iter().flat_map(|h| h.to_be_bytes()).collect();
    // Length (4), "password" (4), no random value (2), no options (1), empty (2).
    body.extend([0, 0, 0, 9, 0x40, 0, 0, 9, 0, 0, 0, 0, 0]);
    body.extend(parameters);
    body
}

fn u32_of(length: usize) -> u32 {
    u32::try_from(length).unwrap_or(u32::MAX)
}

/// Turns the code of the chip into words.
#[must_use]
pub fn refused(code: u32) -> Failure {
    let text = format!("the security chip refuses this (code {code:#x})");
    Failure::new(ErrorCode::Unavailable, text)
}

/// A value preceded by its length, as the chip wants it.
fn sized(data: &[u8]) -> Vec<u8> {
    let length = u16::try_from(data.len()).unwrap_or(u16::MAX);
    let mut all = length.to_be_bytes().to_vec();
    all.extend(data);
    all
}
