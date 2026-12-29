//! Opens connections, to the own application and to other endpoints.

use std::net::{SocketAddrV4, TcpStream};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::{Duration, Instant};

use qf_types::{ErrorCode, Failure, OrFail};
use rustix::event::PollFlags;
use rustix::io::Errno;
use rustix::net::{
    AddressFamily, SocketAddrUnix, SocketFlags, SocketType, bind, connect, socket_with, sockopt,
};

use crate::Stop;

/// How long the application may take to accept a connection.
const PATIENCE: Duration = Duration::from_secs(10);
const FLAGS: SocketFlags = SocketFlags::CLOEXEC.union(SocketFlags::NONBLOCK);

/// From now on the application gets an error when this connection closes, no
/// matter why. That also holds if this process is killed.
///
/// # Errors
///
/// Fails only if the connection does not exist any more.
pub fn doubt(app: &TcpStream) -> Result<(), Failure> {
    linger(app, Some(Duration::ZERO))
}

/// Everything has arrived: closing is a regular end again.
pub(crate) fn trust(app: &TcpStream) -> Result<(), Failure> {
    linger(app, None)
}

fn linger(app: &TcpStream, time: Option<Duration>) -> Result<(), Failure> {
    sockopt::set_socket_linger(app, time).or_fail(ErrorCode::Unavailable, "application")
}

/// Connects to the own application. It sees `from` as the address of the caller.
///
/// # Errors
///
/// Fails if nobody listens there or the application does not accept.
pub fn dial(from: SocketAddrV4, to: SocketAddrV4, stop: &Stop) -> Result<TcpStream, Failure> {
    let what = "the application does not accept";
    let socket = socket_with(AddressFamily::INET, SocketType::STREAM, FLAGS, None)
        .or_fail(ErrorCode::Unavailable, what)?;
    bind(&socket, &from).or_fail(ErrorCode::Unavailable, what)?;
    match connect(&socket, &to) {
        Ok(()) => {}
        Err(Errno::INPROGRESS) => {
            let deadline = Instant::now() + PATIENCE;
            stop.wait(&[(&socket, PollFlags::OUT)], Some(deadline))?;
            if stop.is_given() {
                return Err(Failure::new(ErrorCode::Denied, "the permission has ended"));
            }
            sockopt::socket_error(&socket)
                .and_then(|result| result)
                .or_fail(ErrorCode::Unavailable, what)?;
        }
        Err(error) => return Err(error).or_fail(ErrorCode::Unavailable, what),
    }
    let app = TcpStream::from(socket);
    doubt(&app)?;
    Ok(app)
}

/// Connects to another endpoint. Never waits: one that does not accept any more
/// counts as not reachable.
///
/// # Errors
///
/// Fails if nobody is there or too many are waiting already.
pub fn knock(place: &Path) -> Result<UnixStream, Failure> {
    let what = "the other endpoint is not reachable";
    let socket = socket_with(AddressFamily::UNIX, SocketType::STREAM, FLAGS, None)
        .or_fail(ErrorCode::Unavailable, what)?;
    SocketAddrUnix::new(place)
        .and_then(|place| connect(&socket, &place))
        .or_fail(ErrorCode::Unavailable, what)?;
    Ok(UnixStream::from(socket))
}

#[cfg(test)]
mod tests {
    use std::os::unix::net::UnixListener;

    use super::*;

    #[test]
    fn an_endpoint_that_does_not_accept_holds_nobody_up() {
        let place = std::env::temp_dir().join(format!("qf-knock-{}", std::process::id()));
        let _listener = UnixListener::bind(&place).unwrap();
        let began = Instant::now();
        // The kernel lets some wait, how many depends on the computer.
        let mut waiting = Vec::new();
        let refused = (0..500).any(|_| match knock(&place) {
            Ok(stream) => {
                waiting.push(stream);
                false
            }
            Err(_) => true,
        });
        std::fs::remove_file(&place).unwrap();
        assert!(began.elapsed() < Duration::from_secs(5));
        assert!(refused || waiting.len() == 500);
        assert!(knock(&place).is_err());
    }
}
