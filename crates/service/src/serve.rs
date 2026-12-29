//! Accepts connections.

use std::io::Write;
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use qf_protocol::{receive, send};
use qf_types::{ErrorCode, Failure, OrFail};
use rustix::net::sockopt::socket_peercred;
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::call::Answer;
use crate::place::Service;

/// More simultaneous connections are closed at once.
const MOST: usize = 32;
/// A question must arrive, and an answer be read, within this time.
const PATIENCE: Duration = Duration::from_secs(10);

/// Handles every connection in a thread of its own, forever.
pub fn serve<F>(listener: &UnixListener, service: Service, converse: F) -> !
where
    F: Fn(&UnixStream) -> Result<(), Failure> + Send + Sync + 'static,
{
    let converse = Arc::new(converse);
    let open = Arc::new(AtomicUsize::new(0));
    let _ = writeln!(std::io::stderr(), "{}: ready", service.name());
    loop {
        let (stream, _) = match listener.accept() {
            Ok(connection) => connection,
            Err(error) => {
                let _ = writeln!(std::io::stderr(), "{}: {error}", service.name());
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
        };
        let place = Place::take(&open);
        if place.number > MOST {
            continue;
        }
        let converse = Arc::clone(&converse);
        std::thread::spawn(move || {
            // Somebody who leaves early only harms themselves.
            let _ = stream
                .set_write_timeout(Some(PATIENCE))
                .or_fail(ErrorCode::Unavailable, "connection")
                .and_then(|()| converse(&stream));
            drop(place);
        });
    }
}

/// Answers one question per connection, and only to these services. `root` is
/// always among the possible callers if `Service::Host` is listed.
pub fn answer<Q, A, F>(listener: &UnixListener, service: Service, callers: &[Service], f: F) -> !
where
    Q: DeserializeOwned,
    A: Serialize,
    F: Fn(Service, Q) -> Result<A, Failure> + Send + Sync + 'static,
{
    let callers = callers.to_vec();
    serve(listener, service, move |stream| {
        let peer = socket_peercred(stream).or_fail(ErrorCode::Unavailable, "caller")?;
        let user = peer.uid.as_raw();
        let known = callers.iter().find(|caller| caller.user() == user);
        let result = match known {
            Some(&caller) => {
                receive(stream, Some(PATIENCE)).and_then(|question| f(caller, question))
            }
            None => Err(Failure::new(ErrorCode::Denied, "this service is internal")),
        };
        send(stream, &Answer::from(result))
    })
}

/// Counts the open connections.
struct Place {
    open: Arc<AtomicUsize>,
    number: usize,
}

impl Place {
    fn take(open: &Arc<AtomicUsize>) -> Self {
        Self {
            number: open.fetch_add(1, Ordering::Relaxed) + 1,
            open: Arc::clone(open),
        }
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        self.open.fetch_sub(1, Ordering::Relaxed);
    }
}
