//! Answers questions for names in the form every program understands (DNS).
//!
//! A Cube only gets to know the names of services it may reach. For all others
//! the answer is "does not exist", without saying whether they do. Names on the
//! internet are a matter of the [gateway](crate::gate).

use std::net::{IpAddr, Ipv4Addr};

/// Longest question. A name has at most 255 bytes.
pub const LIMIT: usize = 1232;

const HEADER: usize = 12;
/// Kinds of a question: an IPv4 address, an IPv6 address, and two that contain
/// addresses besides other things.
const ADDRESS: u16 = 1;
const LONG_ADDRESS: u16 = 28;
const SERVICE: u16 = 64;
const WEBSITE: u16 = 65;
/// Class of a question: the internet.
const INTERNET: u16 = 1;
/// How long a program may remember the answer, in seconds.
const REMEMBER: u32 = 5;
/// Longest answer in one packet for a program that does not ask for more.
const PACKET: usize = 512;

const FORMAT_ERROR: u8 = 1;
const FAILED: u8 = 2;
const NO_SUCH_NAME: u8 = 3;
const NOT_SUPPORTED: u8 = 4;

/// One question for a name.
pub struct Question<'a> {
    /// The question as received, up to its end.
    message: &'a [u8],
    /// The name in small letters.
    pub name: String,
    kind: u16,
    class: u16,
    room: usize,
}

/// Reads a question. `None` means that this is none at all and must not be
/// answered.
///
/// # Errors
///
/// If it cannot be understood, the error is the answer to it.
#[must_use]
pub fn read(message: &[u8]) -> Option<Result<Question<'_>, Vec<u8>>> {
    let header: &[u8; HEADER] = message.first_chunk()?;
    if header[2] & 0x80 != 0 {
        return None; // an answer
    }
    let operation = (header[2] >> 3) & 0x0F;
    if operation != 0 {
        return Some(Err(reply(header, &[], NOT_SUPPORTED, None)));
    }
    let count = u16::from_be_bytes([header[4], header[5]]);
    let parsed = (count == 1).then(|| parse(message)).flatten();
    let Some((name, kind, class, end)) = parsed else {
        return Some(Err(reply(header, &[], FORMAT_ERROR, None)));
    };
    // Whoever adds something says with it that longer answers are welcome.
    let extended = header[10..] != [0, 0];
    Some(Ok(Question {
        message: &message[..end],
        name,
        kind,
        class,
        room: if extended { LIMIT } else { PACKET },
    }))
}

/// Asks for the address of a name, a `long` one or one of IPv4.
#[must_use]
pub fn question(name: &str, long: bool) -> Vec<u8> {
    let mut message = vec![0, 0, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    for part in name.split('.') {
        // Checked names have shorter parts. Anything else is no question then.
        message.push(u8::try_from(part.len()).unwrap_or(u8::MAX));
        message.extend(part.as_bytes());
    }
    message.push(0);
    let kind = if long { LONG_ADDRESS } else { ADDRESS };
    message.extend(kind.to_be_bytes());
    message.extend(INTERNET.to_be_bytes());
    message
}

impl Question<'_> {
    /// The name belongs to this address.
    #[must_use]
    pub fn address(&self, address: Ipv4Addr) -> Vec<u8> {
        let wanted = (self.kind, self.class) == (ADDRESS, INTERNET);
        self.reply(0, wanted.then_some(address))
    }

    /// The name exists, but there is nothing of the wanted kind.
    #[must_use]
    pub fn nothing(&self) -> Vec<u8> {
        self.reply(0, None)
    }

    /// The name does not exist.
    #[must_use]
    pub fn unknown(&self) -> Vec<u8> {
        self.reply(NO_SUCH_NAME, None)
    }

    /// Nobody could be asked.
    #[must_use]
    pub fn failed(&self) -> Vec<u8> {
        self.reply(FAILED, None)
    }

    /// Whether the answer would contain addresses besides other things. Programs also
    /// ask for the addresses alone.
    #[must_use]
    pub const fn is_useless(&self) -> bool {
        matches!(self.kind, SERVICE | WEBSITE)
    }

    /// Whether this asks for an address of IPv6.
    #[must_use]
    pub const fn is_long(&self) -> bool {
        self.kind == LONG_ADDRESS
    }

    /// The question for a server on the internet, with nothing but what is needed.
    #[must_use]
    pub fn plain(&self) -> Vec<u8> {
        // "Recursion wanted", one question.
        let mut message = [&self.message[..2], &[1, 0, 0, 1, 0, 0, 0, 0, 0, 0]].concat();
        message.extend(&self.message[HEADER..]);
        message
    }

    /// Cuts an answer that does not fit into one packet. The program then asks
    /// again over TCP.
    #[must_use]
    pub fn fit(&self, answer: Vec<u8>) -> Vec<u8> {
        if answer.len() <= self.room {
            return answer;
        }
        let mut short = self.nothing();
        short[2] |= 0x02;
        short
    }

    fn reply(&self, code: u8, address: Option<Ipv4Addr>) -> Vec<u8> {
        reply(self.message, &self.message[HEADER..], code, address)
    }
}

fn reply(header: &[u8], body: &[u8], code: u8, address: Option<Ipv4Addr>) -> Vec<u8> {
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
    reply
}

/// Reads name, kind, class and the end of the question.
fn parse(question: &[u8]) -> Option<(String, u16, u16, usize)> {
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

/// The addresses an answer contains. Its other parts are not looked at.
#[must_use]
pub fn addresses(answer: &[u8]) -> Vec<IpAddr> {
    collect(answer).unwrap_or_default()
}

fn collect(answer: &[u8]) -> Option<Vec<IpAddr>> {
    let mut place = parse(answer)?.3;
    let count = u16::from_be_bytes([*answer.get(6)?, *answer.get(7)?]);
    let mut found = Vec::new();
    for _ in 0..count {
        place = skip_name(answer, place)?;
        let [a, b, c, d, _, _, _, _, e, f] = *answer.get(place..)?.first_chunk()?;
        let data = place + 10;
        let length = usize::from(u16::from_be_bytes([e, f]));
        let content = answer.get(data..data + length)?;
        let kind = (u16::from_be_bytes([a, b]), u16::from_be_bytes([c, d]));
        let address = match kind {
            (ADDRESS, INTERNET) => <[u8; 4]>::try_from(content).ok().map(IpAddr::from),
            (LONG_ADDRESS, INTERNET) => <[u8; 16]>::try_from(content).ok().map(IpAddr::from),
            _ => None,
        };
        found.extend(address);
        place = data + length;
    }
    Some(found)
}

/// The end of a name. A reference to an earlier place ends it.
fn skip_name(message: &[u8], mut place: usize) -> Option<usize> {
    loop {
        match *message.get(place)? {
            0 => return Some(place + 1),
            length @ 1..=63 => place += 1 + usize::from(length),
            0xC0.. => return Some(place + 2),
            _ => return None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DB: Ipv4Addr = Ipv4Addr::new(198, 18, 0, 1);

    fn question(name: &str, kind: u16) -> Vec<u8> {
        let mut data = super::question(name, false);
        data[..2].copy_from_slice(&[0xAB, 0xCD]);
        let end = data.len() - 4;
        data[end..end + 2].copy_from_slice(&kind.to_be_bytes());
        data
    }

    fn ask(question: &[u8]) -> Option<Vec<u8>> {
        Some(match read(question)? {
            Ok(question) if question.name == "db" => question.address(DB),
            Ok(question) => question.unknown(),
            Err(reply) => reply,
        })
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

    #[test]
    fn a_question_for_the_internet_contains_nothing_else() {
        let mut message = question("Example.org", 1);
        let plain = message.clone();
        message[11] = 1;
        message.extend([0, 0, 41, 16, 0, 0, 0, 0, 0, 0, 0]);
        let question = read(&message).unwrap().unwrap();
        assert_eq!(question.name, "example.org");
        assert_eq!(question.plain(), plain);
        assert_eq!(question.fit(vec![0; 1000]).len(), 1000);
    }

    #[test]
    fn a_long_answer_is_cut_and_says_so() {
        let message = question("example.org", 16);
        let question = read(&message).unwrap().unwrap();
        let cut = question.fit(vec![0; 1000]);
        assert_eq!((cut[2] & 0x02, cut.len()), (2, message.len()));
    }

    #[test]
    fn all_addresses_of_an_answer_are_found() {
        let mut answer = question("www.example.org", 1);
        (answer[2], answer[7]) = (0x81, 3);
        // It is another name for example.org, which has two addresses.
        answer.extend([0xC0, 12, 0, 5, 0, 1, 0, 0, 0, 9, 0, 2, 0xC0, 16]);
        for last in [1, 2] {
            answer.extend([0xC0, 16, 0, 1, 0, 1, 0, 0, 0, 9, 0, 4, 192, 0, 2, last]);
        }
        let expected: [IpAddr; 2] = [[192, 0, 2, 1].into(), [192, 0, 2, 2].into()];
        assert_eq!(addresses(&answer), expected);
        for length in 0..answer.len() {
            assert!(addresses(&answer[..length]).is_empty(), "{length}");
        }
        let mut answer = super::question("example.org", true);
        (answer[2], answer[7]) = (0x81, 1);
        answer.extend([0xC0, 12, 0, 28, 0, 1, 0, 0, 0, 9, 0, 16]);
        let long: IpAddr = "2001:db8::1".parse().unwrap();
        answer.extend(match long {
            IpAddr::V6(long) => long.octets(),
            IpAddr::V4(_) => [0; 16],
        });
        assert_eq!(addresses(&answer), [long]);
    }
}
