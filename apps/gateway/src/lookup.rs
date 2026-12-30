//! Asks the name servers that this server uses itself.

use std::fs;
use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream, UdpSocket};
use std::time::Duration;

use qf_crypto::random_key;
use qf_flow::dns::Question;
use qf_types::{ErrorCode, Failure, OrFail};

/// Where the system names them.
const SERVERS: &str = "/etc/resolv.conf";
/// How long one of them may take for an answer.
const PATIENCE: Duration = Duration::from_secs(3);
/// The system itself does not ask more of them either.
const MOST: usize = 3;
/// Longest answer in one packet if nothing else was agreed.
const PACKET: usize = 512;
/// Length of the number and the marks at the beginning of a message.
const NUMBER: usize = 2;
const HEADER: usize = 12;
const CUT: u8 = 0x02;

/// Finds the answer to a question.
pub fn look_up(question: &Question<'_>) -> Result<Vec<u8>, Failure> {
    let text = fs::read_to_string(SERVERS).or_fail(ErrorCode::Unavailable, "name servers")?;
    let mut message = question.plain();
    // The number is only for this server. The program gets its own one back.
    let own: [u8; NUMBER] = [message[0], message[1]];
    let mut last = Failure::new(ErrorCode::Unavailable, "this server has no name server");
    for server in servers(&text) {
        let random = random_key()?;
        message[..NUMBER].copy_from_slice(&random[..NUMBER]);
        match ask(server, &message) {
            Ok(mut answer) => {
                answer[..NUMBER].copy_from_slice(&own);
                return Ok(answer);
            }
            Err(error) => {
                let text = format!("the name server {} does not answer: {error}", server.ip());
                last = Failure::new(ErrorCode::Unavailable, text);
            }
        }
    }
    Err(last)
}

fn servers(text: &str) -> Vec<SocketAddr> {
    let lines = text.lines().filter_map(|line| {
        let mut words = line.split_whitespace();
        let named = words.next() == Some("nameserver");
        // An address within one network carries the name of its device.
        let address: IpAddr = words.next()?.split('%').next()?.parse().ok()?;
        named.then(|| SocketAddr::new(address, 53))
    });
    lines.take(MOST).collect()
}

fn ask(server: SocketAddr, message: &[u8]) -> std::io::Result<Vec<u8>> {
    let any = if server.is_ipv4() {
        "0.0.0.0:0"
    } else {
        "[::]:0"
    };
    let socket = UdpSocket::bind(any)?;
    // From here on, only this server can answer.
    socket.connect(server)?;
    socket.set_read_timeout(Some(PATIENCE))?;
    socket.send(message)?;
    let mut answer = vec![0; PACKET];
    // Whatever does not belong to the question is skipped, but not for long.
    for _ in 0..8 {
        let length = socket.recv(&mut answer)?;
        if belongs(&answer[..length], message) {
            answer.truncate(length);
            if answer[2] & CUT != 0 {
                return ask_for_all(server, message);
            }
            return Ok(answer);
        }
    }
    Err(std::io::Error::other("wrong answers"))
}

/// Asks again over TCP, because the answer does not fit into one packet.
fn ask_for_all(server: SocketAddr, message: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut stream = TcpStream::connect_timeout(&server, PATIENCE)?;
    stream.set_read_timeout(Some(PATIENCE))?;
    stream.set_write_timeout(Some(PATIENCE))?;
    let length = u16::try_from(message.len()).map_err(std::io::Error::other)?;
    stream.write_all(&[&length.to_be_bytes()[..], message].concat())?;
    let mut length = [0; 2];
    stream.read_exact(&mut length)?;
    let mut answer = vec![0; usize::from(u16::from_be_bytes(length))];
    stream.read_exact(&mut answer)?;
    if belongs(&answer, message) {
        return Ok(answer);
    }
    Err(std::io::Error::other("a wrong answer"))
}

/// Whether this is an answer to exactly this question. An error may come without
/// repeating it.
fn belongs(answer: &[u8], message: &[u8]) -> bool {
    let question = &message[HEADER..];
    let same = |repeated: &[u8]| repeated.eq_ignore_ascii_case(question);
    answer.len() >= HEADER
        && answer[..NUMBER] == message[..NUMBER]
        && answer[2] & 0x80 != 0
        && match u16::from_be_bytes([answer[4], answer[5]]) {
            0 => answer[3] & 0x0F != 0,
            _ => answer
                .get(HEADER..HEADER + question.len())
                .is_some_and(same),
        }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_servers_are_read_as_the_system_does() {
        let text = "# nameserver 192.0.2.9\nsearch example.org\nnameserver 192.0.2.1\n\
                    nameserver fe80::1%eth0\nnameserver x\n";
        let expected = ["192.0.2.1:53", "[fe80::1]:53"];
        assert_eq!(servers(text), expected.map(|text| text.parse().unwrap()));
    }

    #[test]
    fn only_the_answer_to_the_own_question_counts() {
        let message = [
            &[7, 7, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0][..],
            b"\x01a\0\0\x01\0\x01",
        ]
        .concat();
        let mut answer = message.clone();
        assert!(!belongs(&answer, &message));
        answer[2] |= 0x80;
        assert!(belongs(&answer, &message));
        answer[HEADER + 1] = b'b';
        assert!(!belongs(&answer, &message));
        assert!(!belongs(&answer[..8], &message));
    }
}
