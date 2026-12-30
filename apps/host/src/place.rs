//! Folders and sockets of the services.

use std::fs::{self, DirBuilder, File, Permissions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt, chown};
use std::os::unix::net::UnixListener;
use std::path::Path;

use qf_service::{DATA, RUN, Service, claim, closing, meeting_places, supervisors};
use qf_types::{ErrorCode, Failure, OrFail};

/// Creates all folders, but never uses a foreign one. The returned lock makes sure that this service runs
/// only once.
pub fn prepare() -> Result<File, Failure> {
    let what = "cannot prepare the folders";
    claim(Path::new(RUN))?;
    claim(Path::new(DATA))?;
    let folders = || -> io::Result<File> {
        folder(Path::new(RUN), 0o755, 0)?;
        // Others may pass through, but not look inside: the user of a Cube has
        // to reach the file system of the Cube.
        folder(Path::new(DATA), 0o711, 0)?;
        folder(&meeting_places(), 0o711, 0)?;
        folder(&supervisors(), 0o700, 0)?;
        File::create(Path::new(RUN).join("host.lock"))
    };
    let lock = folders().or_fail(ErrorCode::Unavailable, what)?;
    if lock.try_lock().is_err() {
        return Err(Failure::new(ErrorCode::Conflict, "it is running already"));
    }
    // The server has started again without losing its memory (soft reboot).
    let _ = fs::remove_file(closing());
    for service in Service::STARTED {
        if let Some(path) = service.data() {
            folder(&path, 0o700, service.user()).or_fail(ErrorCode::Unavailable, what)?;
        }
    }
    Ok(lock)
}

/// Opens the socket of a service. Everybody may knock at it. Each service
/// decides itself whom it answers.
pub fn listen(service: Service) -> Result<UnixListener, Failure> {
    let path = service.socket();
    let _ = fs::remove_file(&path);
    let listener = UnixListener::bind(&path).and_then(|listener| {
        fs::set_permissions(&path, Permissions::from_mode(0o666))?;
        Ok(listener)
    });
    listener.or_fail(ErrorCode::Unavailable, "cannot open a socket")
}

fn folder(path: &Path, mode: u32, owner: u32) -> io::Result<()> {
    DirBuilder::new().recursive(true).mode(mode).create(path)?;
    fs::set_permissions(path, Permissions::from_mode(mode))?;
    chown(path, Some(owner), Some(owner))
}
