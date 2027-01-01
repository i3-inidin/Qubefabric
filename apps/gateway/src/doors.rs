//! The ports of the server that are open to the internet.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{JoinHandle, spawn};

use qf_capability::{Entry, Port};
use qf_desk::{Crowd, Desk, serve};
use qf_flow::{Hall, Stop, Talk, open_hall};
use rustix::event::PollFlags;

use crate::visitors;

/// Places for visitors from one address. Many people can share one.
const SHARE: usize = 512;

/// Listens at all open ports.
pub struct Doors {
    desk: Arc<Desk>,
    crowd: Arc<Crowd<IpAddr>>,
    open: Mutex<BTreeMap<Port, Door>>,
}

struct Door {
    stop: Arc<Stop>,
    threads: Vec<JoinHandle<()>>,
}

impl Doors {
    /// None is open yet. At most this many visitors are served at a time.
    pub fn new(desk: &Arc<Desk>, most: usize) -> Self {
        Self {
            desk: Arc::clone(desk),
            crowd: Crowd::new(most, SHARE),
            open: Mutex::default(),
        }
    }

    /// Opens and closes ports until exactly these are open. On return the closed
    /// ones are free for others. Says which ones could not be opened.
    pub fn settle(&self, entries: &[Entry]) -> Vec<String> {
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        let wanted = |port: &Port| entries.iter().any(|entry| entry.port == *port);
        let closed: Vec<Port> = open.keys().copied().filter(|port| !wanted(port)).collect();
        for port in closed {
            if let Some(door) = open.remove(&port) {
                door.stop.give();
                for thread in door.threads {
                    let _ = thread.join();
                }
            }
        }
        let mut problems = Vec::new();
        for entry in entries {
            if open.contains_key(&entry.port) {
                continue;
            }
            match self.open(entry.port) {
                Ok(door) => drop(open.insert(entry.port, door)),
                Err(error) => {
                    let port = entry.port;
                    problems.push(format!(
                        "port {port} of this server cannot be opened: {error}"
                    ));
                }
            }
        }
        problems
    }

    fn open(&self, port: Port) -> io::Result<Door> {
        if port.is_udp() {
            return self.open_halls(port);
        }
        let listener = listen(port.number().get())?;
        listener.set_nonblocking(true)?;
        let stop = Arc::new(Stop::new().map_err(io::Error::other)?);
        let (desk, crowd, signal) = (
            Arc::clone(&self.desk),
            Arc::clone(&self.crowd),
            Arc::clone(&stop),
        );
        let accept = move || accept(&listener, &signal);
        let thread = spawn(move || {
            serve(&desk, &crowd, accept, move |desk, visitor| {
                visitors::receive(desk, port, visitor);
            });
        });
        Ok(Door {
            stop,
            threads: vec![thread],
        })
    }

    /// The same for single parcels (UDP), one place for each kind of addresses.
    fn open_halls(&self, port: Port) -> io::Result<Door> {
        let at = |address: IpAddr| {
            let place = SocketAddr::from((address, port.number().get()));
            open_hall(place, false).and_then(Hall::new)
        };
        let mut halls = vec![at(Ipv4Addr::UNSPECIFIED.into())?];
        match at(Ipv6Addr::UNSPECIFIED.into()) {
            Err(error) if error.kind() == io::ErrorKind::AddrInUse => return Err(error),
            // A server without IPv6 has other errors.
            hall => halls.extend(hall),
        }
        let stop = Arc::new(Stop::new().map_err(io::Error::other)?);
        let threads = halls.into_iter().map(|hall| {
            let (desk, crowd, signal) = (
                Arc::clone(&self.desk),
                Arc::clone(&self.crowd),
                Arc::clone(&stop),
            );
            let hall = RefCell::new(hall);
            let accept = move || next_talk(&mut hall.borrow_mut(), &signal);
            spawn(move || {
                serve(&desk, &crowd, accept, move |desk, talk| {
                    visitors::converse(desk, port, talk);
                });
            })
        });
        let threads = threads.collect();
        Ok(Door { stop, threads })
    }
}

/// Waits for the next visitor who sends parcels. `None` once the port is to be
/// closed.
fn next_talk(hall: &mut Hall, stop: &Stop) -> Option<io::Result<(Talk, IpAddr)>> {
    loop {
        let _ = stop.wait(&[(hall.socket(), PollFlags::IN)], None);
        if stop.is_given() {
            return None;
        }
        match hall.receive() {
            Ok(None) => {}
            Ok(Some(talk)) => {
                let who = neighbourhood(talk.from.ip());
                return Some(Ok((talk, who)));
            }
            Err(error) => return Some(Err(error)),
        }
    }
}

/// Waits for the next visitor. `None` once the port is to be closed.
fn accept(
    listener: &TcpListener,
    stop: &Stop,
) -> Option<io::Result<(std::net::TcpStream, IpAddr)>> {
    let _ = stop.wait(&[(listener, PollFlags::IN)], None);
    if stop.is_given() {
        return None;
    }
    Some(listener.accept().map(|(visitor, from)| {
        let address = from.ip().to_canonical();
        (visitor, neighbourhood(address))
    }))
}

/// Everybody has countless IPv6 addresses, but usually within one network.
fn neighbourhood(address: IpAddr) -> IpAddr {
    match address {
        IpAddr::V4(_) => address,
        IpAddr::V6(long) => IpAddr::V6(Ipv6Addr::from(u128::from(long) >> 64 << 64)),
    }
}

/// On all addresses of the server, of both kinds if it has both.
fn listen(port: u16) -> io::Result<TcpListener> {
    let both = TcpListener::bind(SocketAddr::from((Ipv6Addr::UNSPECIFIED, port)));
    both.or_else(|error| match error.kind() {
        io::ErrorKind::AddrInUse | io::ErrorKind::PermissionDenied => Err(error),
        _ => TcpListener::bind(SocketAddr::from((Ipv4Addr::UNSPECIFIED, port))),
    })
}
