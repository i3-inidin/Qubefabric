//! Carries single parcels (UDP).
//!
//! UDP knows no connections. Parcels between the same two places belong to one
//! conversation here. It gets a protected channel of its own like any connection,
//! and ends when both sides have been silent for a while.
//!
//! As always with UDP, a parcel may get lost. Nothing waits for it.

use std::collections::HashMap;
use std::io::{self, ErrorKind, IoSliceMut};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4, SocketAddrV6, UdpSocket};
use std::os::fd::{AsFd, AsRawFd};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use nix::sys::socket::{
    ControlMessageOwned, MsgFlags, SockaddrIn, SockaddrIn6, SockaddrStorage, recvmsg, setsockopt,
    sockopt as more,
};
use qf_crypto::{Channel, Step};
use qf_types::{ErrorCode, Failure, OrFail};
use rustix::event::PollFlags;
use rustix::net::{AddressFamily, SocketFlags, SocketType, bind, socket_with, sockopt};

use crate::carry::done;
use crate::pace::book;
use crate::{Amount, Stop};

/// After such a silence, a conversation is over.
const SILENCE: Duration = Duration::from_secs(120);
/// So many parcels wait until the channel is open.
const EARLY: usize = 64;
/// Until then, those may still come through the hall after the conversation began.
const BEGINNING: Duration = Duration::from_secs(1);
/// So many conversations are remembered at one place.
const TALKS: usize = 4096;
/// Whoever was refused is not heard again for so long.
const REST: Duration = Duration::from_secs(2);
const LARGEST: usize = 65_535;

/// A place where parcels arrive. It sorts them by conversation.
pub struct Hall {
    socket: UdpSocket,
    buffer: Vec<u8>,
    /// Room for what the kernel says about a parcel.
    notes: Vec<u8>,
    talks: HashMap<(SocketAddr, SocketAddr), Early>,
}

/// The way to a conversation for parcels that still arrive in the hall.
struct Early {
    parcels: SyncSender<Vec<u8>>,
    alive: Weak<()>,
}

/// A conversation that has just begun.
pub struct Talk {
    /// Who speaks.
    pub from: SocketAddr,
    /// To whom, as written on the parcel.
    pub to: SocketAddr,
    socket: UdpSocket,
    early: Receiver<Vec<u8>>,
    _alive: Arc<()>,
}

impl Talk {
    /// Does not hear this speaker for a moment. Otherwise a program that does not
    /// stop would cause the same work with each parcel.
    pub fn rest(self) {
        std::thread::sleep(REST);
    }
}

/// Opens a place for parcels.
///
/// With `all`, it also gets those that are meant for other addresses and led here by
/// the rules of the kernel. That needs a right. Without it, conversations can have
/// sockets at the same port.
///
/// # Errors
///
/// Fails if the port is in use or the right is missing.
pub fn open_hall(at: SocketAddr, all: bool) -> io::Result<UdpSocket> {
    let socket = prepare(at)?;
    if all {
        setsockopt(&socket, more::IpTransparent, &true)?;
    } else {
        sockopt::set_socket_reuseaddr(&socket, true)?;
    }
    bind(&socket, &at)?;
    Ok(socket)
}

fn prepare(at: SocketAddr) -> io::Result<UdpSocket> {
    let family = if at.is_ipv4() {
        AddressFamily::INET
    } else {
        AddressFamily::INET6
    };
    let socket = socket_with(family, SocketType::DGRAM, SocketFlags::CLOEXEC, None)?;
    if at.is_ipv6() {
        sockopt::set_ipv6_v6only(&socket, true)?;
    }
    Ok(UdpSocket::from(socket))
}

/// A socket that speaks from one place to another one only.
///
/// # Errors
///
/// Fails if the own address does not belong to this network.
pub fn speak(from: SocketAddr, to: SocketAddr) -> io::Result<UdpSocket> {
    let socket = prepare(from)?;
    // Many conversations can lead to the same port.
    sockopt::set_socket_reuseaddr(&socket, true)?;
    if from.is_ipv6() {
        // The program has written to this address, but for IPv6 the kernel only takes those
        // of a device as one's own.
        sockopt::set_ipv6_freebind(&socket, true)?;
    }
    bind(&socket, &from)?;
    socket.connect(to)?;
    Ok(socket)
}

/// A socket that speaks with an address on the internet.
///
/// # Errors
///
/// Fails if there is no way.
pub fn speak_out(to: SocketAddr) -> Result<UdpSocket, Failure> {
    let any: IpAddr = if to.is_ipv4() {
        Ipv4Addr::UNSPECIFIED.into()
    } else {
        Ipv6Addr::UNSPECIFIED.into()
    };
    let socket = UdpSocket::bind((any, 0)).and_then(|socket| {
        socket.connect(to)?;
        Ok(socket)
    });
    socket.or_fail(ErrorCode::Unavailable, "no way to this address")
}

impl Hall {
    /// Sorts what arrives at this socket, see [`open_hall`].
    ///
    /// # Errors
    ///
    /// Fails if it is no socket for parcels.
    pub fn new(socket: UdpSocket) -> io::Result<Self> {
        if socket.local_addr()?.is_ipv4() {
            setsockopt(&socket, more::Ipv4OrigDstAddr, &true)?;
        } else {
            setsockopt(&socket, more::Ipv6OrigDstAddr, &true)?;
        }
        Ok(Self {
            socket,
            buffer: vec![0; LARGEST],
            notes: vec![0; 256],
            talks: HashMap::new(),
        })
    }

    /// To wait for the next parcel.
    #[must_use]
    pub const fn socket(&self) -> &UdpSocket {
        &self.socket
    }

    /// Takes the next parcel. If it begins a conversation, that is returned.
    ///
    /// # Errors
    ///
    /// Fails if no parcel can be received.
    pub fn receive(&mut self) -> io::Result<Option<Talk>> {
        let (length, from, to) = self.hear()?;
        let mut parcel = self.buffer[..length].to_vec();
        if let Some(early) = self.talks.get(&(from, to)) {
            match early.parcels.try_send(parcel) {
                Err(TrySendError::Disconnected(back)) => parcel = back,
                // If there is no room, it is lost.
                _ => return Ok(None),
            }
        }
        if self.talks.len() >= TALKS {
            self.talks.retain(|_, talk| talk.alive.strong_count() > 0);
            if self.talks.len() >= TALKS {
                return Ok(None);
            }
        }
        // From here on, the kernel gives the parcels of this conversation to it.
        let socket = speak(to, from)?;
        let (parcels, early) = sync_channel(EARLY);
        let _ = parcels.try_send(parcel);
        let alive = Arc::new(());
        let entry = Early {
            parcels,
            alive: Arc::downgrade(&alive),
        };
        self.talks.insert((from, to), entry);
        Ok(Some(Talk {
            from,
            to,
            socket,
            early,
            _alive: alive,
        }))
    }

    /// Length, sender and receiver of the next parcel.
    fn hear(&mut self) -> io::Result<(usize, SocketAddr, SocketAddr)> {
        let mut parts = [IoSliceMut::new(&mut self.buffer)];
        let got = recvmsg::<SockaddrStorage>(
            self.socket.as_raw_fd(),
            &mut parts,
            Some(self.notes.as_mut_slice()),
            MsgFlags::empty(),
        )?;
        let from = got.address.as_ref().and_then(|from| {
            let short: Option<SocketAddr> = from.as_sockaddr_in().map(|from| (*from).into());
            short.or_else(|| from.as_sockaddr_in6().map(|from| (*from).into()))
        });
        let mut to = None;
        for note in got.cmsgs()? {
            match note {
                ControlMessageOwned::Ipv4OrigDstAddr(place) => {
                    to = Some(SocketAddrV4::from(SockaddrIn::from(place)).into());
                }
                ControlMessageOwned::Ipv6OrigDstAddr(place) => {
                    to = Some(SocketAddrV6::from(SockaddrIn6::from(place)).into());
                }
                _ => {}
            }
        }
        match (from, to) {
            (Some(from), Some(to)) => Ok((got.bytes, from, to)),
            _ => Err(io::Error::other("a parcel without addresses")),
        }
    }
}

/// Carries the parcels of a conversation until both sides have been silent for a
/// while, or the other endpoint ends it.
pub fn carry_talk(talk: &Talk, channel: Channel, stop: &Stop) -> (Amount, Result<(), Failure>) {
    carry(&talk.socket, Some(&talk.early), channel, stop)
}

/// The same for a socket that speaks with one place only.
pub fn carry_parcels(
    socket: &UdpSocket,
    channel: Channel,
    stop: &Stop,
) -> (Amount, Result<(), Failure>) {
    carry(socket, None, channel, stop)
}

fn carry(
    socket: &UdpSocket,
    early: Option<&Receiver<Vec<u8>>>,
    mut channel: Channel,
    stop: &Stop,
) -> (Amount, Result<(), Failure>) {
    let mut amount = Amount::default();
    let result = socket
        .set_nonblocking(true)
        .or_fail(ErrorCode::Unavailable, "parcels")
        .and_then(|()| exchange(socket, early, &mut channel, stop, &mut amount));
    if result.is_ok() {
        // The other side then knows that this was on purpose.
        let _ = channel.finish();
    }
    (amount, result)
}

fn exchange(
    socket: &UdpSocket,
    early: Option<&Receiver<Vec<u8>>>,
    channel: &mut Channel,
    stop: &Stop,
    amount: &mut Amount,
) -> Result<(), Failure> {
    let mut buffer = vec![0; LARGEST];
    let (mut out, mut begun) = (Vec::new(), 0);
    let mut back = Vec::new();
    let start = Instant::now();
    let mut latest = start;
    loop {
        if stop.is_given() {
            return Err(Failure::new(ErrorCode::Denied, "the permission has ended"));
        }
        let mut wanted = (PollFlags::empty(), PollFlags::empty());
        let mut moved = (0, 0);
        if begun == out.len() {
            out.clear();
            begun = 0;
            if let Some(parcel) = early.and_then(|early| early.try_recv().ok()) {
                pack(&mut out, &parcel);
            } else {
                match socket.recv(&mut buffer) {
                    Ok(length) => pack(&mut out, &buffer[..length]),
                    Err(error) => {
                        check(error)?;
                        wanted.0 = PollFlags::IN;
                    }
                }
            }
        }
        if begun < out.len() {
            let step = channel.write(&out[begun..])?;
            if let Some(count) = done(step, &mut wanted.1)? {
                begun += count;
                moved.0 = count;
            }
        }
        match channel.read(&mut buffer)? {
            Step::End => return Ok(()),
            step => {
                if let Some(count) = done(step, &mut wanted.1)? {
                    back.extend_from_slice(&buffer[..count]);
                    moved.1 = count;
                }
            }
        }
        while let Some(parcel) = unpack(&mut back) {
            if let Err(error) = socket.send(&parcel) {
                check(error)?;
            }
        }
        if moved != (0, 0) {
            latest = Instant::now();
            amount.sent += moved.0 as u64;
            amount.received += moved.1 as u64;
            if let Some(until) = book(moved.0 as u64, moved.1 as u64) {
                stop.pause(until);
            }
        } else if latest.elapsed() >= SILENCE {
            return Ok(());
        } else if !wanted.0.is_empty() || !wanted.1.is_empty() {
            let mut files: Vec<(&dyn AsFd, PollFlags)> = Vec::new();
            if !wanted.0.is_empty() {
                files.push((socket, wanted.0));
            }
            if !wanted.1.is_empty() {
                files.push((channel.socket(), wanted.1));
            }
            // That nothing came in time is no failure here.
            let until = if early.is_some() && start.elapsed() < BEGINNING {
                Instant::now() + BEGINNING / 20
            } else {
                latest + SILENCE
            };
            let _ = stop.wait(&files, Some(until));
        }
    }
}

/// Only one failure says something about the other side. Whatever else happens to a
/// parcel, it is lost.
fn check(error: io::Error) -> Result<(), Failure> {
    if error.kind() == ErrorKind::ConnectionRefused {
        return Err(error).or_fail(ErrorCode::Unavailable, "nobody listens there");
    }
    Ok(())
}

/// A channel carries one stream of bytes, so each parcel says how long it is.
fn pack(line: &mut Vec<u8>, parcel: &[u8]) {
    // None is longer than that.
    let length = u16::try_from(parcel.len()).unwrap_or(u16::MAX);
    line.extend(length.to_be_bytes());
    line.extend(&parcel[..usize::from(length)]);
}

/// Takes the first parcel out, if it has arrived completely.
fn unpack(line: &mut Vec<u8>) -> Option<Vec<u8>> {
    let length = usize::from(u16::from_be_bytes(*line.first_chunk()?));
    if line.len() < 2 + length {
        return None;
    }
    let parcel = line[2..2 + length].to_vec();
    line.drain(..2 + length);
    Some(parcel)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parcels_stay_what_they_are() {
        let mut line = Vec::new();
        for parcel in [&b"one"[..], b"", &[7; 60_000]] {
            pack(&mut line, parcel);
        }
        let mut arrived = Vec::new();
        let mut parcels = Vec::new();
        for part in line.chunks(1000) {
            arrived.extend_from_slice(part);
            while let Some(parcel) = unpack(&mut arrived) {
                parcels.push(parcel);
            }
        }
        assert_eq!(parcels.len(), 3);
        assert_eq!(parcels[0], b"one");
        assert!(parcels[1].is_empty() && parcels[2] == [7; 60_000]);
    }

    #[test]
    fn a_hall_sorts_parcels_by_conversation() {
        let any = SocketAddr::from((Ipv4Addr::LOCALHOST, 0));
        let socket = open_hall(any, false).unwrap();
        let place = socket.local_addr().unwrap();
        let mut hall = Hall::new(socket).unwrap();
        let first = UdpSocket::bind(any).unwrap();
        let second = UdpSocket::bind(any).unwrap();
        for (speaker, word) in [(&first, b"a"), (&first, b"b"), (&second, b"c")] {
            speaker.send_to(word, place).unwrap();
        }
        let talk = hall.receive().unwrap().unwrap();
        assert_eq!((talk.from, talk.to), (first.local_addr().unwrap(), place));
        assert!(hall.receive().unwrap().is_none());
        let other = hall.receive().unwrap().unwrap();
        assert_eq!(other.from, second.local_addr().unwrap());
        assert_eq!(talk.early.recv().unwrap(), b"a");
        assert_eq!(talk.early.recv().unwrap(), b"b");
        // From now on, the kernel sorts.
        first.send_to(b"d", place).unwrap();
        let mut word = [0; 8];
        assert_eq!(talk.socket.recv(&mut word).unwrap(), 1);
        assert_eq!(word[0], b'd');
        talk.socket.send(b"answer").unwrap();
        assert_eq!(first.recv(&mut word).unwrap(), 6);
    }
}
