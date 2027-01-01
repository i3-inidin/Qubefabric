//! One endpoint process, seen from its supervisor.

use std::fs::{self, Permissions};
use std::io::IoSlice;
use std::mem::MaybeUninit;
use std::net::UdpSocket;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::os::unix::fs::{PermissionsExt, chown};
use std::os::unix::net::{UnixListener, UnixStream};
use std::process::{Child, Stdio};
use std::sync::mpsc::SyncSender;
use std::time::{Duration, Instant};

use qf_flow::link::{EVENTS, Ear, Event, Order, say};
use qf_service::{ENDPOINTS, meeting_place};
use qf_types::{ErrorCode, Failure, Id, OrFail};
use rustix::net::{SendAncillaryBuffer, SendAncillaryMessage, SendFlags, sendmsg};

use crate::group::EndpointGroup;
use crate::keeper::News;
use crate::network;
use crate::post::{Kind, Post};

const WHAT: &str = "cannot start the endpoint";
/// How long the endpoint may take to deliver the last data.
const FINISH: Duration = Duration::from_secs(5);

/// A running endpoint. Dropping it ends it, and with it all its connections.
pub(crate) struct Endpoint {
    child: Child,
    link: UnixStream,
    group: EndpointGroup,
}

/// Opens the place where the endpoints of other Cubes find this one. It stays
/// when an endpoint has to be replaced.
pub(crate) fn open_place(service: &Id) -> Result<UnixListener, Failure> {
    let path = meeting_place(service);
    let _ = fs::remove_file(&path);
    let listener = UnixListener::bind(&path).and_then(|listener| {
        chown(&path, Some(0), Some(ENDPOINTS))?;
        fs::set_permissions(&path, Permissions::from_mode(0o660))?;
        Ok(listener)
    });
    listener.or_fail(ErrorCode::Unavailable, WHAT)
}

/// Gives sockets to the endpoint that it may not open itself.
fn hand_over(link: &UnixStream, halls: &[UdpSocket]) -> Result<(), Failure> {
    let halls: Vec<BorrowedFd<'_>> = halls.iter().map(AsFd::as_fd).collect();
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(4))];
    let mut notes = SendAncillaryBuffer::new(&mut space);
    notes.push(SendAncillaryMessage::ScmRights(&halls));
    let word = [IoSlice::new(b"s")];
    let sent = sendmsg(link, &word, &mut notes, SendFlags::empty());
    sent.or_fail(ErrorCode::Unavailable, WHAT).map(|_| ())
}

impl Endpoint {
    /// Starts an endpoint in the network of this thread. The kernel ends it as
    /// soon as this thread is gone. `number` tells its messages from those of an
    /// earlier one.
    pub(crate) fn start(
        post: &Post,
        place: &UnixListener,
        number: u32,
        news: SyncSender<News>,
    ) -> Result<Self, Failure> {
        let (link, theirs) = UnixStream::pair().or_fail(ErrorCode::Unavailable, WHAT)?;
        if matches!(post.kind, Kind::Cube(..)) {
            hand_over(&link, &network::open_halls()?)?;
        }
        let place = place.try_clone().or_fail(ErrorCode::Unavailable, WHAT)?;
        let ear = link.try_clone().or_fail(ErrorCode::Unavailable, WHAT)?;
        let group = EndpointGroup::of(&post.instance);
        group.create(&post.instance, post.kind)?;
        let mut command = post.command()?;
        let child = command
            .env_clear()
            .current_dir("/")
            .stdin(OwnedFd::from(place))
            .stdout(OwnedFd::from(theirs))
            .stderr(Stdio::null())
            .spawn()
            .or_fail(ErrorCode::Unavailable, WHAT)?;
        // From here on, leaving early ends it.
        let endpoint = Self { child, link, group };
        endpoint.group.admit(endpoint.child.id())?;
        std::thread::spawn(move || {
            let mut ear = Ear::new(ear, EVENTS);
            while let Ok(event) = ear.hear::<Event>() {
                if news.send(News::Event(number, event)).is_err() {
                    return;
                }
            }
            let _ = news.send(News::Gone(number));
        });
        Ok(endpoint)
    }

    /// Gives it an order. It must take it by the deadline.
    pub(crate) fn tell(&self, order: &Order, deadline: Instant) -> Result<(), Failure> {
        say(&self.link, order, Some(deadline))
    }

    /// Lets it deliver what is still on its way, then ends it.
    pub(crate) fn finish(mut self) {
        let deadline = Instant::now() + FINISH;
        if self.tell(&Order::Finish, deadline).is_ok() {
            while Instant::now() < deadline && matches!(self.child.try_wait(), Ok(None)) {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        // None of this does anything if it has ended already. The group also
        // covers what the endpoint should never have started.
        let _ = self.child.kill();
        let _ = self.group.end();
        let _ = self.child.wait();
    }
}
