//! Encrypts a small secret so that only this very chip can open it.
//!
//! The chip derives a parent key from a seed that never leaves it, the same one
//! every time. Nothing stays in the chip: what it returns is kept on the disk and
//! is worthless on any other computer.

use std::io::{Read, Write};

use qf_types::{ErrorCode, Failure};

use crate::{Chip, OWNER, sized};

const CREATE_PRIMARY: u32 = 0x0000_0131;
const CREATE: u32 = 0x0000_0153;
const LOAD: u32 = 0x0000_0157;
const UNSEAL: u32 = 0x0000_015E;

/// Fixed to this chip and parent, made by the chip, usable without a password,
/// for protecting others only, no lock after failed attempts.
const PARENT_KIND: u32 = 1 << 1 | 1 << 4 | 1 << 5 | 1 << 6 | 1 << 10 | 1 << 16 | 1 << 17;
/// The same, but the content comes from outside.
const SECRET_KIND: u32 = 1 << 1 | 1 << 4 | 1 << 6 | 1 << 10;
/// More does not fit into the chip.
const LARGEST: usize = 128;

/// Seals a secret of up to 128 bytes. The result is not secret.
///
/// # Errors
///
/// Fails if the chip refuses, for example because its owner set a password.
pub fn seal<D: Read + Write>(chip: &mut Chip<D>, secret: &[u8]) -> Result<Vec<u8>, Failure> {
    if secret.len() > LARGEST {
        return Err(Failure::new(ErrorCode::Invalid, "too long for the chip"));
    }
    let parent = parent(chip)?;
    // No password for the secret, then the secret itself.
    let content = [sized(&[]), sized(secret)].concat();
    let mut public = vec![0, 0x08, 0, 0x0B]; // sealed data, SHA-256
    public.extend(SECRET_KIND.to_be_bytes());
    public.extend([0, 0, 0, 0x10, 0, 0]); // no policy, no scheme, nothing unique
    let answer = chip.order(CREATE, &[parent], &creation(&content, &public))?;
    // After the size of all parameters (4), two values follow with their sizes.
    let first = part(&answer, 4)?;
    let second = part(&answer, 4 + first.len())?;
    Ok([first, second].concat())
}

/// Opens what [`seal`] has returned on this very computer.
///
/// # Errors
///
/// Fails on any other one.
pub fn unseal<D: Read + Write>(chip: &mut Chip<D>, sealed: &[u8]) -> Result<Vec<u8>, Failure> {
    let parent = parent(chip)?;
    let handle = handle(&chip.order(LOAD, &[parent], sealed)?)?;
    let answer = chip.order(UNSEAL, &[handle], &[])?;
    Ok(part(&answer, 4)?[2..].to_vec())
}

fn parent<D: Read + Write>(chip: &mut Chip<D>) -> Result<u32, Failure> {
    let mut public = vec![0, 0x23, 0, 0x0B]; // elliptic curve, SHA-256
    public.extend(PARENT_KIND.to_be_bytes());
    public.extend([0, 0]); // no policy
    public.extend([0, 0x06, 0, 0x80, 0, 0x43]); // AES, 128 bits, CFB
    public.extend([0, 0x10, 0, 0x03, 0, 0x10]); // no scheme, P-256, no derivation
    public.extend([0, 0, 0, 0]); // nothing unique
    let content = [sized(&[]), sized(&[])].concat();
    handle(&chip.order(CREATE_PRIMARY, &[OWNER], &creation(&content, &public))?)
}

/// Content and description, then no further information and no chosen state of
/// the computer.
fn creation(content: &[u8], public: &[u8]) -> Vec<u8> {
    [&sized(content)[..], &sized(public), &[0, 0], &[0, 0, 0, 0]].concat()
}

fn handle(answer: &[u8]) -> Result<u32, Failure> {
    let first = answer.first_chunk::<4>().ok_or_else(unexpected)?;
    Ok(u32::from_be_bytes(*first))
}

/// A value together with its size in front.
fn part(answer: &[u8], start: usize) -> Result<&[u8], Failure> {
    let rest = answer.get(start..).ok_or_else(unexpected)?;
    let size = rest.first_chunk::<2>().ok_or_else(unexpected)?;
    let end = 2 + usize::from(u16::from_be_bytes(*size));
    rest.get(..end).ok_or_else(unexpected)
}

fn unexpected() -> Failure {
    let text = "the security chip gave an unexpected answer";
    Failure::new(ErrorCode::Unavailable, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_answer_is_no_value() {
        assert_eq!(part(&[0, 0, 0, 9, 0, 2, 7, 8, 1], 4).unwrap(), [0, 2, 7, 8]);
        for wrong in [&[0, 0, 0, 0][..], &[0, 0, 0, 0, 0, 3, 1], &[]] {
            assert!(part(wrong, 4).is_err());
        }
        assert!(handle(&[1, 2, 3]).is_err());
    }
}
