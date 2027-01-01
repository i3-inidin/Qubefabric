//! From the first to the last moment.

use std::io::IoSliceMut;
use std::mem::MaybeUninit;
use std::net::UdpSocket;
use std::os::fd::AsFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

use qf_crypto::ChannelKey;
use qf_flow::link::{Ear, Event, ORDERS, Order};
use qf_flow::{Book, Rights};
use qf_service::{enter, uptime};
use qf_types::{ErrorCode, Failure, OrFail};
use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, recvmsg};
use rustix::process::{Resource, Rlimit, setrlimit};

use crate::Desk;

/// How long data on its way may take in the end.
const LAST_DATA: Duration = Duration::from_secs(3);

/// Everything a program of this kind begins with.
pub struct Place {
    /// Shared by all threads.
    pub desk: Arc<Desk>,
    /// Where other endpoints call.
    pub guests: UnixListener,
    /// The words of the supervisor.
    pub ear: Ear,
}

/// Prepares this process for at most this many connections, and so many of them
/// with one other service. The supervisor has to start it.
///
/// # Errors
///
/// Fails if somebody else has started it.
pub fn open(most: usize, share: usize) -> Result<Place, Failure> {
    let guests = enter()?;
    let link = link()?;
    limit(most)?;
    let ear = link.try_clone().or_fail(ErrorCode::Unavailable, "link")?;
    // More than a million connections would have to follow each other in every
    // second for a number to come back.
    let book = Arc::new(Book::new(most, share).counting_from(uptime()? << 20));
    Ok(Place {
        desk: Arc::new(Desk::new(ChannelKey::generate()?, link, book)),
        guests,
        ear: Ear::new(ear, ORDERS),
    })
}

/// The connection to the supervisor comes as standard output.
fn link() -> Result<UnixStream, Failure> {
    let what = "please use qf";
    let output = std::io::stdout().as_fd().try_clone_to_owned();
    let link = UnixStream::from(output.or_fail(ErrorCode::Invalid, what)?);
    link.peer_addr().or_fail(ErrorCode::Invalid, what)?;
    Ok(link)
}

/// The sockets that the supervisor of a Cube has opened for it: this process may not
/// open any that take parcels for other addresses. They come before anything else.
///
/// # Errors
///
/// Fails if somebody else has started it.
pub fn halls() -> Result<Vec<UdpSocket>, Failure> {
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(4))];
    let mut notes = RecvAncillaryBuffer::new(&mut space);
    let mut word = [0; 1];
    let output = std::io::stdout();
    let got = recvmsg(
        output.as_fd(),
        &mut [IoSliceMut::new(&mut word)],
        &mut notes,
        RecvFlags::CMSG_CLOEXEC,
    );
    if got.or_fail(ErrorCode::Invalid, "please use qf")?.bytes != 1 {
        return Err(Failure::new(ErrorCode::Invalid, "please use qf"));
    }
    let mut halls = Vec::new();
    for note in notes.drain() {
        if let RecvAncillaryMessage::ScmRights(sockets) = note {
            halls.extend(sockets.map(UdpSocket::from));
        }
    }
    Ok(halls)
}

/// Enough for all permitted connections, and not more than that.
fn limit(most: usize) -> Result<(), Failure> {
    // Two sockets and a signal for each, once more for those still greeting.
    let files = 6 * most as u64 + 64;
    for (resource, most) in [(Resource::Nofile, files), (Resource::Core, 0)] {
        let limit = Rlimit {
            current: Some(most),
            maximum: Some(most),
        };
        setrlimit(resource, limit).or_fail(ErrorCode::Unavailable, "cannot set limits")?;
    }
    Ok(())
}

/// Ends connections whose permission nobody has renewed.
pub fn watch(desk: &Arc<Desk>) {
    let at = Arc::clone(desk);
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_secs(1));
            // Whatever goes wrong here, there must be no connection left that
            // nobody permits any more.
            if uptime().and_then(|now| at.book.expire(now)).is_err() {
                std::process::exit(1);
            }
            at.sum_up();
        }
    });
}

/// Does what the supervisor says until it says that the end has come. `settle`
/// is called with all new permissions and says what does not work.
///
/// # Errors
///
/// Fails if the supervisor has gone or the permissions cannot be used. Nothing
/// may continue then.
pub fn obey(
    desk: &Desk,
    ear: &mut Ear,
    settle: impl Fn(&Rights) -> Vec<String>,
) -> Result<(), Failure> {
    loop {
        match ear.hear()? {
            Order::Renew {
                passport,
                names,
                door,
            } => {
                let now = uptime()?;
                *desk.names() = names;
                let renewed = Rights::read(*passport, desk.key.public(), now).and_then(|rights| {
                    let revision = rights.revision();
                    let ended = desk.book.renew(rights, door, now)?;
                    Ok(Event::Renewed {
                        revision,
                        ended,
                        problems: settle(&*desk.book.rights(now)?),
                        callers: desk.book.callers(),
                    })
                });
                match renewed {
                    Ok(event) => desk.tell(&event)?,
                    Err(failure) => {
                        desk.tell(&Event::Rejected(failure.to_string()))?;
                        return Err(failure);
                    }
                }
            }
            Order::Finish => return Ok(()),
        }
    }
}

/// Lets data arrive that is still on its way. `idle` says whether nobody is
/// being served any more.
pub fn finish(desk: &Desk, idle: impl Fn() -> bool) {
    let deadline = Instant::now() + LAST_DATA;
    // The program may have opened a connection in its very last moment.
    std::thread::sleep(Duration::from_millis(50));
    while !(idle() && desk.book.is_empty()) {
        if Instant::now() > deadline {
            desk.note("ended    connections were still open when the program ended".to_owned());
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}
