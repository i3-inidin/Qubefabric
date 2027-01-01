//! What the firewall of this server lets in.

use std::collections::BTreeSet;
use std::io::Write;
use std::process::Stdio;

use qf_capability::{Net, Port};
use qf_protocol::OPEN_PORT;
use qf_types::{ErrorCode, Failure, OrFail};
use serde::{Deserialize, Serialize};

use crate::system::program;

const NFT: &str = "/usr/sbin/nft";
const TABLE: &str = "qubefabric_guard";
/// Websites and their certificates. If nobody uses them, nothing listens there.
const WEB: [u16; 2] = [80, 443];

/// One more door, for something that is not a Cube.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Opening {
    first: u16,
    last: u16,
    udp: bool,
    /// Who gets in, or everybody.
    from: Option<Net>,
}

/// How nftables calls addresses of this kind.
fn family(net: &Net) -> &'static str {
    if net.first().is_ipv4() { "ip" } else { "ip6" }
}

impl Opening {
    /// Reads `5432`, `8000-8010`, `51820/udp` or `5432@203.0.113.0/24`.
    pub(super) fn parse(text: &str) -> Result<Self, Failure> {
        let read = || {
            let (ports, from) = match text.split_once('@') {
                Some((ports, from)) => (ports, Some(Net::parse(from).ok()?)),
                None => (text, None),
            };
            let (ports, udp) = match ports.split_once('/') {
                Some((ports, "udp")) => (ports, true),
                Some((ports, "tcp")) => (ports, false),
                Some(_) => return None,
                None => (ports, false),
            };
            let (first, last) = ports.split_once('-').unwrap_or((ports, ports));
            let (first, last) = (first.parse().ok()?, last.parse().ok()?);
            (0 < first && first <= last).then_some(Self {
                first,
                last,
                udp,
                from,
            })
        };
        read().ok_or_else(|| {
            let text = format!(
                "{text:?} is no port. For example: 5432, 8000-8010, 51820/udp or \
                 5432@203.0.113.0/24"
            );
            Failure::new(ErrorCode::Invalid, text)
        })
    }

    fn rule(&self) -> String {
        let from = self
            .from
            .map_or_else(String::new, |net| format!("{} saddr {net} ", family(&net)));
        let kind = if self.udp { "udp" } else { "tcp" };
        format!("{from}{kind} dport {}-{} accept", self.first, self.last)
    }
}

impl std::fmt::Display for Opening {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.first)?;
        if self.last != self.first {
            write!(f, "-{}", self.last)?;
        }
        if self.udp {
            write!(f, "/udp")?;
        }
        self.from.map_or(Ok(()), |net| write!(f, "@{net}"))
    }
}

/// Everything that decides about the rules.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Doors {
    /// Ports of SSH.
    pub(super) ssh: BTreeSet<u16>,
    /// Who reaches SSH and the web interface, or everybody.
    pub(super) managers: Vec<Net>,
    /// Ports that lead to Cubes.
    pub(super) cubes: BTreeSet<Port>,
    pub(super) more: Vec<Opening>,
}

impl Doors {
    /// The whole table. It only refuses: whatever another firewall refuses stays
    /// refused.
    pub(super) fn table(&self) -> String {
        let mut rules = vec![
            "iif lo accept".to_owned(),
            "ct state established,related accept".to_owned(),
            // Connections that began before this table did. Nothing begins like that.
            "tcp flags & (syn | ack) != syn accept".to_owned(),
            "meta l4proto { icmp, ipv6-icmp } accept".to_owned(),
            // Answers to the question for an address.
            "udp sport 67 udp dport 68 accept".to_owned(),
            "ip6 saddr fe80::/10 udp dport 546 accept".to_owned(),
        ];
        let list = |ports: &mut dyn Iterator<Item = u16>| {
            let all: Vec<String> = ports.map(|port| port.to_string()).collect();
            all.join(", ")
        };
        let mut management = self.ssh.iter().copied().chain([OPEN_PORT]);
        let management = list(&mut management);
        if self.managers.is_empty() {
            rules.push(format!("tcp dport {{ {management} }} accept"));
        }
        for net in &self.managers {
            let family = family(net);
            rules.push(format!(
                "{family} saddr {net} tcp dport {{ {management} }} accept"
            ));
        }
        let open = |udp| {
            let ports = self.cubes.iter().filter(move |port| port.is_udp() == udp);
            ports.map(|port| port.number().get())
        };
        let cubes: BTreeSet<u16> = open(false).chain(WEB).collect();
        let cubes = list(&mut cubes.into_iter());
        rules.push(format!("tcp dport {{ {cubes} }} accept"));
        let cubes = list(&mut open(true));
        if !cubes.is_empty() {
            rules.push(format!("udp dport {{ {cubes} }} accept"));
        }
        rules.extend(self.more.iter().map(Opening::rule));
        rules.push("counter drop".to_owned());
        format!(
            "table inet {TABLE}\n\
             delete table inet {TABLE}\n\
             table inet {TABLE} {{\n\
             chain input {{\n\
             type filter hook input priority -10; policy accept;\n\
             {}\n\
             }}\n\
             }}\n",
            rules.join("\n")
        )
    }
}

/// Puts a table into the kernel in place of the present one, in a single step.
pub(super) fn apply(table: &str) -> Result<(), Failure> {
    let what = "cannot set the firewall";
    let mut nft = program(NFT);
    nft.args(["-f", "-"]);
    let child = nft
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn();
    let mut child = child.or_fail(ErrorCode::Unavailable, what)?;
    if let Some(mut stdin) = child.stdin.take() {
        // If it ends early, its answer tells why.
        let _ = stdin.write_all(table.as_bytes());
    }
    let output = child.wait_with_output();
    let output = output.or_fail(ErrorCode::UnknownOutcome, what)?;
    if output.status.success() {
        return Ok(());
    }
    let reason = String::from_utf8_lossy(&output.stderr);
    let text = format!("{what}: {}", reason.trim());
    Err(Failure::new(ErrorCode::Unavailable, text))
}

/// Takes the table away. There need not be one.
pub(super) fn clear() -> Result<(), Failure> {
    apply(&format!("table inet {TABLE}\ndelete table inet {TABLE}\n"))
}

/// Whether the kernel has the table.
pub(super) fn is_there() -> bool {
    let mut nft = program(NFT);
    nft.args(["list", "table", "inet", TABLE]);
    crate::system::answer(nft).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doors_are_read_and_shown() {
        for text in [
            "5432",
            "8000-8010",
            "51820/udp",
            "5432@203.0.113.0/24",
            "53/udp@2001:db8::/32",
        ] {
            assert_eq!(Opening::parse(text).unwrap().to_string(), text);
        }
        for text in ["0", "10-5", "http", "80/sctp", "80@everybody", "70000", ""] {
            assert!(Opening::parse(text).is_err(), "{text}");
        }
    }

    #[test]
    fn the_table_ends_with_a_refusal() {
        let doors = Doors {
            ssh: [22].into(),
            managers: vec![Net::parse("203.0.113.7").unwrap()],
            cubes: [Port::parse("25").unwrap(), Port::parse("53/udp").unwrap()].into(),
            more: vec![Opening::parse("51820/udp").unwrap()],
        };
        let table = doors.table();
        assert!(table.contains("\nip saddr 203.0.113.7/32 tcp dport { 22, 7443 } accept\n"));
        assert!(table.contains("\ntcp dport { 25, 80, 443 } accept\nudp dport { 53 } accept\n"));
        assert!(table.contains("\nudp dport 51820-51820 accept\ncounter drop\n"));
        let open = Doors::default().table();
        assert!(open.contains("\ntcp dport { 7443 } accept\n"));
    }
}
