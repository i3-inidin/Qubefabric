//! Accepts connections.

use std::fs::{self, DirBuilder, File, Permissions};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use qf_audit::{Audit, Journal};
use qf_control::{Control, Executor};
use qf_crypto::random_name;
use qf_login::Accounts;
use qf_protocol::{Greeting, Message, SOCKET, receive, send};
use qf_types::{ErrorCode, Failure, OrFail};

use crate::helper::Helper;

/// More simultaneous connections are closed at once.
const MOST: usize = 32;
/// A question must arrive, and an answer be read, within this time.
const PATIENCE: Duration = Duration::from_secs(10);

/// Runs the service until it is ended from outside.
pub fn serve(accounts: Accounts, data: &Path) -> Result<(), Failure> {
    let (listener, _lock) = listen(Path::new(SOCKET))?;
    let audit = Audit::open(&data.join("audit"))?;
    let control = Arc::new(Control::new(accounts, Helper::find()?, audit)?);
    let open = Arc::new(AtomicUsize::new(0));
    let _ = writeln!(std::io::stderr(), "qf-api: ready at {SOCKET}");
    loop {
        let (stream, _) = match listener.accept() {
            Ok(connection) => connection,
            Err(error) => {
                let _ = writeln!(std::io::stderr(), "qf-api: {error}");
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
        };
        let place = Place::take(&open);
        if place.number > MOST {
            continue;
        }
        let control = Arc::clone(&control);
        std::thread::spawn(move || {
            // A client that leaves early only harms itself.
            let _ = converse(&control, &stream);
            drop(place);
        });
    }
}

fn converse<E: Executor, J: Journal>(
    control: &Control<E, J>,
    stream: &UnixStream,
) -> Result<(), Failure> {
    let limit = stream.set_write_timeout(Some(PATIENCE));
    limit.or_fail(ErrorCode::Unavailable, "connection")?;
    let nonce = random_name()?;
    let greeting = Greeting { nonce };
    send(stream, &greeting)?;
    let message: Message = receive(stream, Some(PATIENCE))?;
    send(stream, &control.answer(&greeting.nonce, &message))
}

/// Opens the socket. The lock makes sure that there is only one service.
fn listen(path: &Path) -> Result<(UnixListener, File), Failure> {
    let what = "cannot open the socket";
    let folder = path.parent().unwrap_or(Path::new("/"));
    let mut builder = DirBuilder::new();
    builder.recursive(true).mode(0o755);
    builder
        .create(folder)
        .or_fail(ErrorCode::Unavailable, what)?;
    // The folder may exist from a Cube started earlier.
    fs::set_permissions(folder, Permissions::from_mode(0o755))
        .or_fail(ErrorCode::Unavailable, what)?;
    let lock = File::create(path.with_extension("lock"));
    let lock = lock.or_fail(ErrorCode::Unavailable, what)?;
    if lock.try_lock().is_err() {
        return Err(Failure::new(ErrorCode::Conflict, "it is running already"));
    }
    let _ = fs::remove_file(path);
    let listener = UnixListener::bind(path).or_fail(ErrorCode::Unavailable, what)?;
    // Everybody may knock. Entry needs a signature.
    fs::set_permissions(path, Permissions::from_mode(0o666))
        .or_fail(ErrorCode::Unavailable, what)?;
    Ok((listener, lock))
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
