//! Answers questions for names in the form every program understands (DNS).
//!
//! A Cube only gets to know the names of services it may reach. For all others
//! the answer is "does not exist", without saying whether they do.

use std::net::Ipv4Addr;

/// Longest question. A name has at most 255 bytes.
pub const LIMIT: usize = 512;

const HEADER: usize = 12;
/// Kind of a question: an IPv4 address.
const ADDRESS: u16 = 1;
/// Class of a question: the internet.
const INTERNET: u16 = 1;
/// How long a program may remember the answer, in seconds.
const REMEMBER: u32 = 5;

const FORMAT_ERROR: u8 = 1;
const NO_SUCH_NAME: u8 = 3;
const NOT_SUPPORTED: u8 = 4;

/// Answers one question. `find` knows the addresses. `None` means that this was
/// no question at all.
pub fn answer(
    question: &[u8],
    find: impl FnOnce(&str) -> Option<Ipv4Addr>,
) -> Option<Vec<u8>> {
    let header: &[u8; HEADER] = question.first_chunk()?;
    if header[2] & 0x80 != 0 {
        return None; // an answer
    }
    let operation = (header[2] >> 3) & 0x0F;
    let count = u16::from_be_bytes([header[4], header[5]]);
    let parsed = (operation == 0 && count == 1)
        .then(|| read(question))
        .flatten();
    let (code, body, address) = match parsed {
        _ if operation != 0 => (NOT_SUPPORTED, &[][..], None),
        None => (FORMAT_ERROR, &[][..], None),
        Some((name, kind, class, end)) => {
            let body = &question[HEADER..end];
            match find(&name) {
                None => (NO_SUCH_NAME, body, None),
                // The name exists, but there is nothing of any other kind.
                Some(address) => {
                    let wanted = (kind, class) == (ADDRESS, INTERNET);
                    (0, body, wanted.then_some(address))
                }
            }
        }
    };
    let mut reply = header[..2].to_vec();
    // Answer, authoritative, "recursion wanted" as asked, recursion available.
    reply.push(0x84 | (header[2] & 0x01));
    reply.push(0x80 | code);
    for count in [
        u16::from(!body.is_empty()),
        u16::from(address.is_some()),
        0,
        0,
    ] {
        reply.extend(count.to_be_bytes());
    }
    reply.extend(body);
    if let Some(address) = address {
        reply.extend([0xC0, 12]); // the same name as in the question
        reply.extend(ADDRESS.to_be_bytes());
        reply.extend(INTERNET.to_be_bytes());
        reply.extend(REMEMBER.to_be_bytes());
        reply.extend(4_u16.to_be_bytes());
        reply.extend(address.octets());
    }
    Some(reply)
}

/// Reads name, kind, class and the end of the question.
fn read(question: &[u8]) -> Option<(String, u16, u16, usize)> {
    let mut name = String::new();
    let mut place = HEADER;
    loop {
        let length = usize::from(*question.get(place)?);
        place += 1;
        if length == 0 {
            break;
        }
        // Larger numbers are references. A question does not need any.
        if length > 63 || name.len() + length > 255 {
            return None;
        }
        let part = question.get(place..place + length)?;
        if !name.is_empty() {
            name.push('.');
        }
        // Names are compared without regard to case.
        name.extend(
            part.iter()
                .map(|&byte| char::from(byte.to_ascii_lowercase())),
        );
        place += length;
    }
    let [a, b, c, d] = *question.get(place..)?.first_chunk()?;
    let (kind, class) = (u16::from_be_bytes([a, b]), u16::from_be_bytes([c, d]));
    Some((name, kind, class, place + 4))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DB: Ipv4Addr = Ipv4Addr::new(198, 18, 0, 1);

    fn question(name: &str, kind: u16) -> Vec<u8> {
        let mut data = vec![0xAB, 0xCD, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0];
        for part in name.split('.') {
            data.push(u8::try_from(part.len()).unwrap());
            data.extend(part.as_bytes());
        }
        data.push(0);
        data.extend(kind.to_be_bytes());
        data.extend([0, 1]);
        data
    }

    fn ask(question: &[u8]) -> Option<Vec<u8>> {
        answer(question, |name| (name == "db").then_some(DB))
    }

    #[test]
    fn a_known_name_gets_its_address() {
        for name in ["db", "DB"] {
            let reply = ask(&question(name, 1)).unwrap();
            assert_eq!(reply[..2], [0xAB, 0xCD]);
            assert_eq!((reply[2] & 0x80, reply[3] & 0x0F), (0x80, 0));
            assert_eq!(reply[7], 1);
            assert_eq!(reply[reply.len() - 4..], DB.octets());
        }
    }

    #[test]
    fn another_kind_exists_but_is_empty() {
        let reply = ask(&question("db", 28)).unwrap();
        assert_eq!((reply[3] & 0x0F, reply[7]), (0, 0));
    }

    #[test]
    fn everything_else_does_not_exist() {
        for name in ["web", "db.example.org", "example.org"] {
            let reply = ask(&question(name, 1)).unwrap();
            assert_eq!((reply[3] & 0x0F, reply[7]), (3, 0), "{name}");
        }
    }

    #[test]
    fn damaged_questions_do_no_harm() {
        let whole = question("db", 1);
        for length in 0..whole.len() {
            let reply = ask(&whole[..length]);
            assert!(reply.is_none_or(|reply| reply[3] & 0x0F == 1), "{length}");
        }
        let mut endless = whole.clone();
        endless[12] = 0xC0; // refers to itself
        endless[13] = 12;
        assert_eq!(ask(&endless).unwrap()[3] & 0x0F, 1);
        // An answer is never answered, or two servers could talk forever.
        let reply = ask(&whole).unwrap();
        assert!(ask(&reply).is_none());
    }
}
