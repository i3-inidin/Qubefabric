//! Ports of this server that lead to a Cube.

use std::io::ErrorKind;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, TcpListener, UdpSocket};

use qf_capability::{Entry, Port};
use qf_quorum::{Change, change, read};
use qf_types::{ErrorCode, Failure, Id};

use crate::tell::{tell, unknown_cube};

/// Says what opening a port means.
pub fn preview_open(entry: &Entry) -> Result<String, Failure> {
    let doors = read()?.doors();
    if let Some(other) = doors.iter().find(|other| other.port == entry.port) {
        let text = format!("already in use: {other}");
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    is_free(entry.port)?;
    let Entry {
        port,
        cube,
        at,
        proxy_protocol,
    } = entry;
    let known = if port.is_udp() {
        format!(
            "{cube} does not learn their addresses. Parcels of one visitor count as one\n\
             \u{20}         connection, until there are none for two minutes"
        )
    } else if *proxy_protocol {
        format!(
            "{cube} learns the address of each visitor with the PROXY protocol,\n\
             \u{20}         version 2. Its program has to expect that, or it understands nothing"
        )
    } else {
        format!("{cube} does not learn the address of its visitors")
    };
    Ok(format!(
        "Open      port {port} of this server for everybody who can reach it ({})\n\
         Leads to  {cube}:{at}\n\
         Effect    whoever connects talks to the program of {cube}\n\
         Visitors  {known}\n\
         Yours     whether the program encrypts and asks who is there, and the firewalls\n\
         \u{20}         on and in front of this server{}",
        port.kind(),
        unknown_cube(cube)?
    ))
}

/// Says what closing it means.
pub fn preview_close(port: Port) -> Result<String, Failure> {
    let state = read()?;
    let Some(entry) = state.entries.iter().find(|entry| entry.port == port) else {
        let text = if state.doors().iter().any(|entry| entry.port == port) {
            format!("port {port} is open for the websites of this server, see: qf site remove")
        } else {
            format!("port {port} is not open anyway")
        };
        return Err(Failure::new(ErrorCode::Invalid, text));
    };
    Ok(format!(
        "Close     {entry}\n\
         Effect    nobody reaches {} through it any more.\n\
         \u{20}         Visitors who are there are cut off at once, data on its way is lost",
        entry.cube
    ))
}

/// Opens a port.
pub fn open(entry: &Entry) -> Result<String, Failure> {
    change(Change::Open(entry.clone()))?;
    // The Cube first, so that it knows the visitors when they come.
    tell(&[&entry.cube, &Id::internet()]).permitted(&format!("open: {entry}"), &[entry.port])
}

/// Closes it and makes sure that no visitor is left.
pub fn close(port: Port) -> Result<String, Failure> {
    let entries = read()?.entries;
    let entry = entries.into_iter().find(|entry| entry.port == port);
    change(Change::Close(port))?;
    let gateway = Id::internet();
    let mut names = vec![&gateway];
    names.extend(entry.as_ref().map(|entry| &entry.cube));
    tell(&names).withdrawn(&format!("port {port} of this server is closed"))
}

/// Makes sure that no other program uses the port.
pub fn is_free(port: Port) -> Result<(), Failure> {
    let everywhere: [IpAddr; 2] = [Ipv4Addr::UNSPECIFIED.into(), Ipv6Addr::UNSPECIFIED.into()];
    for address in everywhere {
        // It is given back at once. A server without IPv6 has other errors.
        let place = (address, port.number().get());
        let tried = if port.is_udp() {
            UdpSocket::bind(place).map(|_| ())
        } else {
            TcpListener::bind(place).map(|_| ())
        };
        if matches!(tried, Err(error) if error.kind() == ErrorKind::AddrInUse) {
            let text = format!("another program of this server uses port {port}");
            return Err(Failure::new(ErrorCode::Conflict, text));
        }
    }
    Ok(())
}
