//! Resource groups: what a run may use, and which processes belong to it.
//!
//! A process cannot leave its group. So the kernel knows for certain whether
//! something of a run is left, even if nobody wrote down what it started.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use qf_types::{ErrorCode, Failure, OrFail};

use crate::allowance::Allowance;
use crate::post::Kind;
use crate::spec::cgroup;

const ROOT: &str = "/sys/fs/cgroup";
/// The group vanished while it was being used.
const NO_DEVICE: i32 = 19;
/// How long ended processes may take to disappear.
const PATIENCE: Duration = Duration::from_secs(2);

/// Limits of an endpoint. Enough for as many connections as it may have.
const ENDPOINT: [(&str, &str); 2] = [("memory.max", "268435456"), ("pids.max", "2200")];
/// The same for the gateway to the internet, which serves all Cubes. A person decides
/// about the rest.
const GATEWAY: [(&str, &str); 1] = [("pids.max", "4400")];

/// The resource group of the endpoint of one run.
pub(crate) struct EndpointGroup(PathBuf);

/// Creates the group all others are in. It belongs to Qubefabric, so nobody else
/// removes it together with a single run.
pub(crate) fn prepare() -> Result<(), Failure> {
    let result = fs::create_dir(path("")).or_else(|error| match error.kind() {
        ErrorKind::AlreadyExists => Ok(()),
        _ => Err(error),
    });
    result.or_fail(ErrorCode::Unavailable, "cannot create resource groups")
}

/// Lets the kernel enforce limits in there. For Cubes, runc does that.
pub(crate) fn enable() -> Result<(), Failure> {
    let folders = [PathBuf::from(ROOT), path("")];
    let result = folders.iter().try_for_each(|folder| {
        fs::write(folder.join("cgroup.subtree_control"), "+cpu +memory +pids")
    });
    result.or_fail(ErrorCode::Unavailable, "cannot create resource groups")
}

/// Whether the kernel still knows processes of this run.
pub(crate) fn is_occupied(instance: &str) -> Result<bool, Failure> {
    occupied(&path(instance))
}

/// Limits how fast a run may use a disk. `line` is in the notation of the kernel.
pub(crate) fn limit_disk(instance: &str, line: &str) -> io::Result<()> {
    for folder in [PathBuf::from(ROOT), path("")] {
        // If that does not work, the next step says so.
        let _ = fs::write(folder.join("cgroup.subtree_control"), "+io");
    }
    fs::write(path(instance).join("io.max"), line)
}

/// Freezes all processes of a run, or lets them go on. Returns once that is done.
pub(crate) fn freeze(instance: &str, frozen: bool) -> io::Result<()> {
    let group = path(instance);
    let wanted = if frozen { "1" } else { "0" };
    fs::write(group.join("cgroup.freeze"), wanted)?;
    let deadline = Instant::now() + PATIENCE;
    loop {
        let events = fs::read_to_string(group.join("cgroup.events"))?;
        let state = events.lines().find_map(|line| line.strip_prefix("frozen "));
        if state == Some(wanted) {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(ErrorKind::TimedOut.into());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// All processes of a run.
pub(crate) fn processes(instance: &str) -> Vec<i32> {
    let list = fs::read_to_string(path(instance).join("cgroup.procs"));
    let list = list.unwrap_or_default();
    list.lines().filter_map(|line| line.parse().ok()).collect()
}

/// Whether this process belongs to the run.
pub(crate) fn contains(instance: &str, process: i32) -> bool {
    let groups = fs::read_to_string(format!("/proc/{process}/cgroup")).unwrap_or_default();
    let own = cgroup(instance);
    groups.lines().any(|line| {
        let rest = line
            .strip_prefix("0::")
            .and_then(|line| line.strip_prefix(&own));
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    })
}

/// Memory in use in MiB.
pub(crate) fn memory(instance: &str) -> Option<u64> {
    let text = fs::read_to_string(path(instance).join("memory.current")).ok()?;
    let bytes: u64 = text.trim().parse().ok()?;
    Some(bytes.div_ceil(1024 * 1024))
}

/// Processor time that a run has used, in microseconds.
pub(crate) fn processor(instance: &str) -> Option<u64> {
    let text = fs::read_to_string(path(instance).join("cpu.stat")).ok()?;
    let used = text
        .lines()
        .find_map(|line| line.strip_prefix("usage_usec "));
    used?.trim().parse().ok()
}

impl EndpointGroup {
    /// The group belonging to this run. It need not exist.
    pub(crate) fn of(instance: &str) -> Self {
        // The name of a run ends with a number, so this one is always free.
        Self(path(&format!("{instance}-endpoint")))
    }

    /// Creates it anew. An endpoint may use as much processor time as its Cube,
    /// but at least half a core: otherwise it could not prove itself in time.
    pub(crate) fn create(&self, instance: &str, kind: Kind) -> Result<(), Failure> {
        self.end()?;
        let create = || {
            fs::create_dir(&self.0)?;
            let limits = match kind {
                Kind::Cube(..) => &ENDPOINT[..],
                Kind::Gateway => &GATEWAY[..],
            };
            for (name, value) in limits {
                fs::write(self.0.join(name), value)?;
            }
            if matches!(kind, Kind::Gateway) {
                for (name, value) in Allowance::present().files() {
                    fs::write(self.0.join(name), value)?;
                }
                return Ok(());
            }
            let time = fs::read_to_string(path(instance).join("cpu.max"))?;
            fs::write(self.0.join("cpu.max"), share(&time))
        };
        create().or_fail(ErrorCode::Unavailable, "cannot limit the endpoint")
    }

    /// Changes limits while it is in use.
    pub(crate) fn limit(&self, limits: &[(&str, String)]) -> Result<(), Failure> {
        for (name, value) in limits {
            fs::write(self.0.join(name), value)
                .or_fail(ErrorCode::Unavailable, "cannot change the limits")?;
        }
        Ok(())
    }

    /// Puts a process into it. Everything it starts later belongs to it as well.
    pub(crate) fn admit(&self, process: u32) -> Result<(), Failure> {
        fs::write(self.0.join("cgroup.procs"), process.to_string())
            .or_fail(ErrorCode::Unavailable, "cannot limit the endpoint")
    }

    /// Ends every process in it and removes it. On success, nothing is left.
    pub(crate) fn end(&self) -> Result<(), Failure> {
        let deadline = Instant::now() + PATIENCE;
        loop {
            let result =
                fs::write(self.0.join("cgroup.kill"), "1").and_then(|()| fs::remove_dir(&self.0));
            match result {
                Err(error) if is_gone(&error) => return Ok(()),
                Ok(()) => return Ok(()),
                Err(_) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(error) => {
                    let what = "processes of the endpoint may be left";
                    return Err(error).or_fail(ErrorCode::UnknownOutcome, what);
                }
            }
        }
    }
}

/// Ends every process in the group of a run. It need not exist.
pub(crate) fn kill(instance: &str) {
    let _ = fs::write(path(instance).join("cgroup.kill"), "1");
}

/// `quota` and `period` in the notation of the kernel.
fn share(time: &str) -> String {
    let mut words = time.split_whitespace();
    let quota = words.next().and_then(|word| word.parse::<u64>().ok());
    let period = words.next().and_then(|word| word.parse::<u64>().ok());
    match (quota, period) {
        (Some(quota), Some(period)) => format!("{} {period}", quota.max(period / 2)),
        // Without a limit for the Cube, "max" stays.
        _ => time.trim().to_owned(),
    }
}

fn path(instance: &str) -> PathBuf {
    PathBuf::from(format!("{ROOT}{}", cgroup(instance)))
}

fn is_gone(error: &io::Error) -> bool {
    // Without the first file there are no resource groups to look at.
    Path::new(ROOT).join("cgroup.controllers").is_file()
        && (error.kind() == ErrorKind::NotFound || error.raw_os_error() == Some(NO_DEVICE))
}

fn occupied(group: &Path) -> Result<bool, Failure> {
    let what = "it is unclear whether processes of this Cube are left";
    let text = match fs::read_to_string(group.join("cgroup.events")) {
        Err(error) if is_gone(&error) => return Ok(false),
        text => text.or_fail(ErrorCode::UnknownOutcome, what)?,
    };
    match text
        .lines()
        .find_map(|line| line.strip_prefix("populated "))
    {
        Some("0") => Ok(false),
        Some("1") => Ok(true),
        _ => Err(Failure::new(ErrorCode::UnknownOutcome, what)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_endpoint_gets_the_time_of_its_cube_but_at_least_half_a_core() {
        assert_eq!(share("200000 100000\n"), "200000 100000");
        assert_eq!(share("1000 100000\n"), "50000 100000");
        assert_eq!(share("max 100000\n"), "max 100000");
    }
}
