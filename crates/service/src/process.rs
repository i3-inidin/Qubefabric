//! What every service does first.

use std::io::stdin;
use std::os::fd::AsFd;
use std::os::unix::net::UnixListener;

use qf_types::{ErrorCode, Failure, OrFail};
use rustix::process::{
    DumpableBehavior, Pid, Signal, getppid, set_dumpable_behavior, set_parent_process_death_signal,
};
use rustix::thread::set_no_new_privs;

/// Prepares a service started by `qf-host` and returns its socket.
///
/// The service ends together with `qf-host`, can never gain rights, and other
/// programs cannot read its memory.
///
/// # Errors
///
/// Fails if it was not started by `qf-host`.
pub fn enter() -> Result<UnixListener, Failure> {
    let what = "cannot prepare the service";
    set_parent_process_death_signal(Some(Signal::TERM)).or_fail(ErrorCode::Unavailable, what)?;
    // The parent may have ended just before that.
    if getppid().is_none_or(|parent| parent == Pid::INIT) {
        return Err(Failure::new(ErrorCode::Invalid, "please start qf-host"));
    }
    set_no_new_privs(true).or_fail(ErrorCode::Unavailable, what)?;
    set_dumpable_behavior(DumpableBehavior::NotDumpable).or_fail(ErrorCode::Unavailable, what)?;
    // The socket comes as standard input. `qf-host` keeps it open as well, so
    // no caller is turned away while a service starts anew.
    let socket = stdin().as_fd().try_clone_to_owned();
    let listener = UnixListener::from(socket.or_fail(ErrorCode::Unavailable, what)?);
    listener
        .local_addr()
        .or_fail(ErrorCode::Invalid, "please start qf-host")?;
    Ok(listener)
}
