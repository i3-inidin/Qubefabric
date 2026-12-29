//! A counter in the security chip.

use std::io::{Read, Write};

use qf_chip::{Chip, OWNER, refused};
use qf_types::{ErrorCode, Failure};

use crate::authority::Counter;

/// Place of the counter, in the range for the owner of the server.
const INDEX: u32 = 0x0180_5146;
/// A counter, readable and countable without a password, and without locking the
/// chip after failed attempts. Only root can reach the chip at all.
const KIND: u32 = 1 << 2 | 1 << 4 | 1 << 17 | 1 << 18 | 1 << 25;
/// Set by the chip after the first count.
const WRITTEN: u32 = 1 << 29;

const DEFINE: u32 = 0x0000_012A;
const REMOVE: u32 = 0x0000_0122;
const INCREMENT: u32 = 0x0000_0134;
const READ: u32 = 0x0000_014E;
const READ_PUBLIC: u32 = 0x0000_0169;

/// The chip does not know the index.
const UNKNOWN_INDEX: u32 = 0x18B;

/// The counter of this installation.
#[derive(Debug)]
pub struct TpmCounter<D>(Chip<D>);

impl<D: Read + Write> TpmCounter<D> {
    /// Finds the counter. `None` if it was never created.
    ///
    /// # Errors
    ///
    /// Fails if the chip does not answer, or if something foreign lies in the
    /// place of the counter.
    pub fn open(device: Chip<D>) -> Result<Option<Self>, Failure> {
        let mut counter = Self(device);
        Ok(counter.exists()?.then_some(counter))
    }

    /// Creates the counter, or takes over the one left by an installation that
    /// was not removed properly. It never starts below an earlier value.
    ///
    /// # Errors
    ///
    /// Fails if the chip refuses, for example because its owner set a password.
    pub fn create(device: Chip<D>) -> Result<Self, Failure> {
        let mut counter = Self(device);
        if !counter.exists()? {
            counter.0.order(DEFINE, &[OWNER], &define())?;
        }
        // Only counting for the first time gives it a value.
        counter.0.order(INCREMENT, &[INDEX, INDEX], &[])?;
        Ok(counter)
    }

    fn exists(&mut self) -> Result<bool, Failure> {
        let reply = self.0.ask(READ_PUBLIC, &INDEX.to_be_bytes())?;
        let public = match reply {
            Ok(public) => public,
            Err(UNKNOWN_INDEX) => return Ok(false),
            Err(code) => return Err(refused(code)),
        };
        // Size (2), index (4), name algorithm (2), kind (4).
        let kind = public.get(8..12).and_then(|kind| kind.try_into().ok());
        if kind.map(u32::from_be_bytes).map(|kind| kind & !WRITTEN) == Some(KIND) {
            return Ok(true);
        }
        let text = "another program uses the place for the counter in the security chip";
        Err(Failure::new(ErrorCode::Conflict, text))
    }

    /// Removes the counter.
    ///
    /// # Errors
    ///
    /// Fails if the chip refuses.
    pub fn remove(mut self) -> Result<(), Failure> {
        self.0.order(REMOVE, &[OWNER, INDEX], &[])?;
        Ok(())
    }
}

impl<D: Read + Write + Send> Counter for TpmCounter<D> {
    fn value(&mut self) -> Result<u64, Failure> {
        // Eight bytes from the beginning.
        let reply = self.0.order(READ, &[INDEX, INDEX], &[0, 8, 0, 0])?;
        // Size of the parameters (4), size of the value (2), value (8).
        let value = reply.get(6..14).and_then(|value| value.try_into().ok());
        value.map(u64::from_be_bytes).ok_or_else(|| {
            let text = "the security chip gave an unexpected answer";
            Failure::new(ErrorCode::Unavailable, text)
        })
    }

    fn increment(&mut self) -> Result<u64, Failure> {
        self.0.order(INCREMENT, &[INDEX, INDEX], &[])?;
        self.value()
    }
}

fn define() -> Vec<u8> {
    // No password for the index (2), then the size of its description (2).
    let mut parameters = vec![0, 0, 0, 14];
    parameters.extend(INDEX.to_be_bytes());
    parameters.extend([0, 0x0B]); // SHA-256
    parameters.extend(KIND.to_be_bytes());
    parameters.extend([0, 0, 0, 8]); // no policy, eight bytes
    parameters
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    /// Answers with prepared bytes and remembers what it was asked.
    #[derive(Default)]
    struct Script {
        answers: VecDeque<Vec<u8>>,
        asked: Vec<Vec<u8>>,
    }

    impl Write for Script {
        fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
            self.asked.push(data.to_vec());
            Ok(data.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl Read for Script {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            let answer = self.answers.pop_front().unwrap_or_default();
            buffer[..answer.len()].copy_from_slice(&answer);
            Ok(answer.len())
        }
    }

    fn answer(code: u32, body: &[u8]) -> Vec<u8> {
        let mut data = vec![0x80, 0x02];
        data.extend(u32::try_from(10 + body.len()).unwrap().to_be_bytes());
        data.extend(code.to_be_bytes());
        data.extend(body);
        data
    }

    fn chip(answers: &[Vec<u8>]) -> Chip<Script> {
        Chip(Script {
            answers: answers.iter().cloned().collect(),
            asked: Vec::new(),
        })
    }

    #[test]
    fn a_busy_chip_is_asked_again() {
        let value = [0, 0, 0, 10, 0, 8, 0, 0, 0, 0, 0, 0, 1, 2];
        let mut counter = TpmCounter(chip(&[answer(0x922, &[]), answer(0, &value)]));
        assert_eq!(counter.value().unwrap(), 258);
        assert_eq!(counter.0.0.asked.len(), 2);
        assert_eq!(counter.0.0.asked[0].len(), 35); // as announced in the head
        assert_eq!(counter.0.0.asked[0][2..6], [0, 0, 0, 35]);
    }

    #[test]
    fn a_foreign_entry_is_never_taken_for_the_counter() {
        let public = |kind: u32| {
            let mut body = vec![0, 14];
            body.extend(INDEX.to_be_bytes());
            body.extend([0, 0x0B]);
            body.extend(kind.to_be_bytes());
            body.extend([0, 0, 0, 8]);
            answer(0, &body)
        };
        assert!(
            TpmCounter::open(chip(&[public(KIND | WRITTEN)]))
                .unwrap()
                .is_some()
        );
        assert!(TpmCounter::open(chip(&[public(KIND | 1)])).is_err());
        let unknown = answer(UNKNOWN_INDEX, &[]);
        assert!(TpmCounter::open(chip(&[unknown])).unwrap().is_none());
    }

    #[test]
    fn silence_and_refusal_are_failures() {
        assert!(TpmCounter(chip(&[])).value().is_err());
        assert!(TpmCounter(chip(&[answer(0x9A2, &[])])).increment().is_err());
    }
}
