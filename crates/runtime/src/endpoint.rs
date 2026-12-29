//! One endpoint process, seen from its supervisor.

use std::fs::{self, Permissions};
use std::os::fd::OwnedFd;
use std::os::unix::fs::{PermissionsExt, chown};
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::SyncSender;
use std::time::{Duration, Instant};

use qf_flow::link::{EVENTS, Ear, Event, Order, say};
use qf_service::{ENDPOINTS, endpoint_user, meeting_place};
use qf_types::{ErrorCode, Failure, Id, OrFail};

use crate::group::EndpointGroup;
use crate::keeper::News;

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

impl Endpoint {
    /// Starts an endpoint in the network of this thread. The kernel ends it as
    /// soon as this thread is gone. `number` tells its messages from those of an
    /// earlier one.
    pub(crate) fn start(
        instance: &str,
        place: &UnixListener,
        first_user: u32,
        number: u32,
        news: SyncSender<News>,
    ) -> Result<Self, Failure> {
        let program = std::env::current_exe().or_fail(ErrorCode::Unavailable, WHAT)?;
        let (link, theirs) = UnixStream::pair().or_fail(ErrorCode::Unavailable, WHAT)?;
        let place = place.try_clone().or_fail(ErrorCode::Unavailable, WHAT)?;
        let ear = link.try_clone().or_fail(ErrorCode::Unavailable, WHAT)?;
        let group = EndpointGroup::of(instance);
        group.create(instance)?;
        let child = Command::new(program.with_file_name("qf-endpoint"))
            .env_clear()
            .current_dir("/")
            // Also takes away all further groups.
            .uid(endpoint_user(first_user))
            .gid(ENDPOINTS)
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
