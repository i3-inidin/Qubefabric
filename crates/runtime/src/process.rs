//! A handle to exactly one process.
//!
//! Process numbers are reused. A handle always means the same process, so a
//! signal can never hit a stranger and the end is certain.

use std::fs;
use std::os::fd::OwnedFd;
use std::time::{Duration, Instant};

use qf_types::{ErrorCode, Failure, OrFail, quoted};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::io::Errno;
use rustix::process::{Pid, PidfdFlags, Signal, pidfd_open, pidfd_send_signal};

/// Handle to a process that was recognised by number and start time.
pub(crate) struct Process {
    handle: OwnedFd,
    pid: i32,
}

impl Process {
    /// Finds the process. `None` means that it has certainly ended.
    pub(crate) fn find(pid: i32, ticks: u64) -> Result<Option<Self>, Failure> {
        let Some(number) = Pid::from_raw(pid) else {
            return Ok(None);
        };
        let handle = match pidfd_open(number, PidfdFlags::empty()) {
            Ok(handle) => Self { handle, pid },
            // No process has this number. While one is just being cleared away, or if
            // the number belongs to a thread by now, kernels use the other two words.
            Err(Errno::SRCH | Errno::INVAL | Errno::NOENT) => return Ok(None),
            Err(error) => return Err(error).or_fail(ErrorCode::Unavailable, "cannot find process"),
        };
        // First the handle, then the comparison. The other way round, the
        // number could change its owner in between.
        match start_ticks(pid) {
            Ok(found) if found != ticks => Ok(None),
            _ if handle.wait(Duration::ZERO)? => Ok(None),
            Ok(_) => Ok(Some(handle)),
            // Something with this number lives. Without its start time nobody
            // knows what it is, so it must not be taken for ended.
            Err(failure) => Err(failure),
        }
    }

    /// Sends a signal.
    pub(crate) fn signal(&self, number: i32) -> Result<(), Failure> {
        let signal = Signal::from_named_raw(number)
            .ok_or_else(|| Failure::new(ErrorCode::Invalid, "unknown signal"))?;
        match pidfd_send_signal(&self.handle, signal) {
            Ok(()) | Err(Errno::SRCH) => Ok(()),
            Err(error) => Err(error).or_fail(ErrorCode::UnknownOutcome, "cannot signal process"),
        }
    }

    /// Whether the program would notice this signal right now.
    ///
    /// The kernel silently drops a signal to the first process of a Cube if
    /// the program has not set up a reaction. That is the case shortly after
    /// the start, and forever for programs that do not care.
    pub(crate) fn listens_to(&self, signal: i32) -> bool {
        fs::read_to_string(format!("/proc/{}/status", self.pid))
            .is_ok_and(|status| listens(&status, signal))
    }

    /// Waits for the end. `false` means that the process still exists.
    pub(crate) fn wait(&self, timeout: Duration) -> Result<bool, Failure> {
        let deadline = Instant::now() + timeout;
        loop {
            let rest = deadline.saturating_duration_since(Instant::now());
            let limit = Timespec::try_from(rest).or_fail(ErrorCode::Invalid, "timeout")?;
            let mut handles = [PollFd::new(&self.handle, PollFlags::IN)];
            match poll(&mut handles, Some(&limit)) {
                Ok(0) => return Ok(false),
                Ok(_) => return Ok(true),
                Err(Errno::INTR) => {}
                Err(error) => {
                    return Err(error).or_fail(ErrorCode::UnknownOutcome, "cannot watch process");
                }
            }
        }
    }
}

/// Start time of a process in kernel ticks since the server started.
pub(crate) fn start_ticks(pid: i32) -> Result<u64, Failure> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat"));
    stat.ok()
        .and_then(|stat| parse_ticks(&stat))
        .ok_or_else(|| {
            let text = format!(
                "it is unclear whether process {pid} still belongs to this Cube, because its start \
             time cannot be read. Nothing was changed"
            );
            Failure::new(ErrorCode::UnknownOutcome, text)
        })
}

/// The start time is field 22. The name in field 2 may contain spaces and
/// brackets, so counting begins after its last closing bracket.
fn parse_ticks(stat: &str) -> Option<u64> {
    let (_, rest) = stat.rsplit_once(')')?;
    rest.split_whitespace().nth(19)?.parse().ok()
}

/// Looks for the signal among the caught (`SigCgt`) and the blocked (`SigBlk`)
/// ones. A blocked signal is kept until the program collects it.
fn listens(status: &str, signal: i32) -> bool {
    let mask = |name: &str| {
        status
            .lines()
            .find_map(|line| line.strip_prefix(name))
            .and_then(|value| u64::from_str_radix(value.trim(), 16).ok())
            .unwrap_or(0)
    };
    (mask("SigCgt:") | mask("SigBlk:")) >> (signal - 1) & 1 == 1
}

/// Translates the stop signal named by an image. Without a name it is SIGTERM.
pub(crate) fn stop_signal(name: Option<&str>) -> Result<i32, Failure> {
    let name = name.unwrap_or("SIGTERM");
    match name.strip_prefix("SIG").unwrap_or(name) {
        "HUP" | "1" => Ok(1),
        "INT" | "2" => Ok(2),
        "QUIT" | "3" => Ok(3),
        "USR1" | "10" => Ok(10),
        "USR2" | "12" => Ok(12),
        "TERM" | "15" => Ok(15),
        "WINCH" | "28" => Ok(28),
        _ => Err(Failure::not_available_yet(&format!(
            "stop signal {}",
            quoted(name)
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn a_confusing_program_name_does_not_shift_the_fields() {
        let fields: Vec<String> = (3..=52).map(|number| number.to_string()).collect();
        let stat = format!("7 (a) b (c)) {}", fields.join(" "));
        assert_eq!(parse_ticks(&stat), Some(22));
        assert_eq!(parse_ticks("damaged"), None);
    }

    #[test]
    fn caught_and_blocked_signals_count_ignored_ones_do_not() {
        let status = "SigBlk:\t0000000000000004\nSigIgn:\t0000000000000001\n\
                      SigCgt:\t0000000000004000\n";
        assert!(listens(status, 15) && listens(status, 3));
        assert!(!listens(status, 1) && !listens(status, 2));
        assert!(!listens("", 15));
    }

    #[test]
    fn a_number_that_names_no_process_means_that_it_has_ended() {
        // The kernel answers for a thread as for a process that is being cleared away.
        let thread = std::thread::spawn(|| {
            let place = fs::read_link("/proc/thread-self").unwrap();
            let number = place.file_name().unwrap().to_str().unwrap();
            Process::find(number.parse().unwrap(), 1).unwrap().is_none()
        });
        assert!(thread.join().unwrap());
    }

    #[test]
    fn the_handle_notices_the_end_and_refuses_a_stranger() {
        let mut child = Command::new("sleep").arg("60").spawn().unwrap();
        let pid = i32::try_from(child.id()).unwrap();
        let ticks = start_ticks(pid).unwrap();
        assert!(Process::find(pid, ticks + 1).unwrap().is_none());
        let process = Process::find(pid, ticks).unwrap().unwrap();
        assert!(!process.wait(Duration::from_millis(10)).unwrap());
        process.signal(15).unwrap();
        assert!(process.wait(Duration::from_secs(10)).unwrap());
        // Ended but not yet collected by its parent: no longer alive.
        assert!(Process::find(pid, ticks).unwrap().is_none());
        child.wait().unwrap();
    }

    #[test]
    fn stop_signals_of_common_images_are_known() {
        assert_eq!(stop_signal(None).unwrap(), 15);
        assert_eq!(stop_signal(Some("SIGQUIT")).unwrap(), 3);
        assert_eq!(stop_signal(Some("INT")).unwrap(), 2);
        assert!(
            stop_signal(Some("SIGRTMIN+3"))
                .unwrap_err()
                .is_missing_function()
        );
    }
}
