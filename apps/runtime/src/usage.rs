//! How much every Cube and the server itself have been using.
//!
//! Every ten seconds somebody looks, and every minute an average is noted. That
//! is kept for a day, but only in memory: a restart of the server ends it.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

use qf_runtime::{Consumed, Cube, consumed, gateway_use};
use qf_service::{DATA, RUN, store};
use qf_types::{ErrorCode, Failure, Id, OrFail, now};
use rustix::fs::statvfs;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const INTERVAL: Duration = Duration::from_secs(10);
/// So many looks make one point.
const LOOKS: u32 = 6;
/// Points of one day.
const KEPT: usize = 24 * 60;
/// Older numbers are not shown as present ones. In seconds.
const PRESENT: u64 = 60;
/// For an average. In seconds.
const RECENT: u64 = 5 * 60;
/// So many points say more than a short peak.
const ENOUGH: u64 = 3;
const SERVER: &str = "server";
const MIB: u64 = 1024 * 1024;

/// What is used at one moment.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Now {
    /// For a Cube 100 is one core, for the server all of them.
    cpu_percent: u64,
    memory_mib: u64,
}

/// A minute: when, processor, memory.
type Point = (u64, u64, u64);

/// The latest look.
#[derive(Serialize, Deserialize)]
struct Latest {
    at: u64,
    all: BTreeMap<String, Now>,
}

/// One Cube or the server.
#[derive(Default)]
struct Meter {
    /// Name of the run, a counter of the used time, and when it was read.
    before: Option<(String, u64, Instant)>,
    sum: (u64, u64),
    looks: u32,
}

/// Looks and notes, for ever.
pub fn keep() {
    let mut meters: BTreeMap<String, Meter> = BTreeMap::new();
    loop {
        // What is missing here is only missing on a page.
        let _ = look(&mut meters);
        sleep(INTERVAL);
    }
}

fn look(meters: &mut BTreeMap<String, Meter>) -> Result<(), Failure> {
    let mut all = BTreeMap::new();
    let mut names = vec![SERVER.to_owned()];
    if let Some((busy, total)) = processor() {
        let meter = meters.entry(SERVER.to_owned()).or_default();
        // The counter for the whole server measures the time itself as well.
        let share = meter.server(busy, total);
        let (used, _) = memory();
        let now = Now {
            cpu_percent: share,
            memory_mib: used,
        };
        meter.note(SERVER, now)?;
        all.insert(SERVER.to_owned(), now);
    }
    let cubes = Cube::all()?;
    let cubes = cubes
        .iter()
        .map(|cube| (cube.name().clone(), consumed(cube)));
    // Its name is reserved, so no Cube has it.
    let gateway = (Id::internet(), gateway_use());
    let everybody: Vec<(Id, Option<Consumed>)> = cubes.chain([gateway]).collect();
    for (id, used) in everybody {
        // Names of Cubes have no dot, so this one is always free.
        let name = format!("cube.{id}");
        names.push(name.clone());
        let Some(used) = used else {
            continue;
        };
        let meter = meters.entry(name.clone()).or_default();
        let now = Now {
            cpu_percent: meter.cube(used.instance, used.microseconds),
            memory_mib: used.memory_mib,
        };
        meter.note(&name, now)?;
        all.insert(name, now);
    }
    // Nobody looks at a Cube any more that was deleted.
    for gone in meters.keys().filter(|name| !names.contains(name)) {
        let _ = fs::remove_file(file(gone));
    }
    meters.retain(|name, _| names.contains(name));
    write("latest", &Latest { at: now(), all })
}

impl Meter {
    /// Percent of one core since the look before.
    fn cube(&mut self, instance: String, used: u64) -> u64 {
        let time = Instant::now();
        let before = self.before.replace((instance.clone(), used, time));
        let Some((_, earlier, since)) = before.filter(|(name, ..)| *name == instance) else {
            return 0;
        };
        let passed = u64::try_from(time.duration_since(since).as_micros()).unwrap_or(u64::MAX);
        share(used.saturating_sub(earlier), passed)
    }

    /// Percent of all cores since the look before. `total` counts the time.
    fn server(&mut self, busy: u64, total: u64) -> u64 {
        let before = self
            .before
            .replace((total.to_string(), busy, Instant::now()));
        let Some((earlier_total, earlier, _)) = before else {
            return 0;
        };
        let passed = total.saturating_sub(earlier_total.parse().unwrap_or(total));
        share(busy.saturating_sub(earlier), passed)
    }

    /// Adds a look. Every minute it becomes a point.
    fn note(&mut self, name: &str, now: Now) -> Result<(), Failure> {
        self.sum.0 += now.cpu_percent;
        self.sum.1 += now.memory_mib;
        self.looks += 1;
        if self.looks < LOOKS {
            return Ok(());
        }
        let looks = u64::from(self.looks);
        let point = (qf_types::now(), self.sum.0 / looks, self.sum.1 / looks);
        (self.sum, self.looks) = ((0, 0), 0);
        let mut points = points(name);
        points.push(point);
        let surplus = points.len().saturating_sub(KEPT);
        points.drain(..surplus);
        write(name, &points)
    }
}

fn share(part: u64, whole: u64) -> u64 {
    if whole == 0 {
        return 0;
    }
    (part.saturating_mul(100) + whole / 2) / whole
}

/// The present use of a Cube.
pub fn present() -> impl Fn(&Id) -> Option<Now> {
    let latest = latest();
    move |cube| latest.get(&format!("cube.{cube}")).copied()
}

/// The course of the last day, of a Cube or of the server.
pub fn course(cube: Option<&Id>) -> Value {
    json!({ "points": points(&name(cube)) })
}

/// The average of the last minutes: processor in percent, memory in MiB. Nothing if
/// it has not been watched for that long.
pub fn average(cube: Option<&Id>) -> Option<(u64, u64)> {
    let mut points = points(&name(cube));
    points.retain(|(at, ..)| at + RECENT >= now());
    let count = points.len() as u64;
    let sum = |part: fn(&Point) -> u64| points.iter().map(part).sum::<u64>();
    (count >= ENOUGH).then(|| {
        let (processor, memory) = (sum(|point| point.1), sum(|point| point.2));
        (processor / count, memory / count)
    })
}

/// So much of the memory of the server this is, in percent.
pub fn part_of_memory(mib: u64) -> u64 {
    let (_, total) = memory();
    share(mib, total)
}

fn name(cube: Option<&Id>) -> String {
    cube.map_or_else(|| SERVER.to_owned(), |cube| format!("cube.{cube}"))
}

/// The server itself.
pub fn server() -> Value {
    let (_, total) = memory();
    let present = latest().get(SERVER).copied();
    let disk = statvfs(DATA).ok();
    let mib = |blocks: fn(&rustix::fs::StatVfs) -> u64| {
        disk.as_ref()
            .map(|disk| blocks(disk).saturating_mul(disk.f_frsize) / MIB)
    };
    json!({
        "name": line("/proc/sys/kernel/hostname"),
        "system": system(),
        "kernel": line("/proc/sys/kernel/osrelease"),
        "version": version(),
        "seconds": qf_service::uptime().ok(),
        "cores": std::thread::available_parallelism().map_or(1, usize::from),
        "cpuPercent": present.map(|now| now.cpu_percent),
        "memoryMib": present.map(|now| now.memory_mib),
        "memoryTotalMib": total,
        "diskFreeMib": mib(|disk| disk.f_bavail),
        "diskTotalMib": mib(|disk| disk.f_blocks),
    })
}

/// The disk of the server: how much of it is used in percent, and how many MiB are
/// free.
pub fn disk() -> Option<(u64, u64)> {
    let disk = statvfs(DATA).ok()?;
    let used = disk.f_blocks.saturating_sub(disk.f_bfree);
    // What only root may use counts as used, as other programs show it.
    let percent = (used * 100).checked_div(used + disk.f_bavail)?;
    Some((percent, disk.f_bavail.saturating_mul(disk.f_frsize) / MIB))
}

/// Name of the server in its network.
pub fn host() -> String {
    line("/proc/sys/kernel/hostname").unwrap_or_default()
}

/// Name of the folder that the programs of this version are in.
fn version() -> Option<String> {
    let program = std::env::current_exe().ok()?;
    Some(
        program
            .parent()?
            .file_name()?
            .to_string_lossy()
            .into_owned(),
    )
}

fn system() -> Option<String> {
    let text = fs::read_to_string("/etc/os-release").ok()?;
    let name = text
        .lines()
        .find_map(|line| line.strip_prefix("PRETTY_NAME="));
    name.map(|name| name.trim_matches('"').to_owned())
}

fn line(path: &str) -> Option<String> {
    Some(fs::read_to_string(path).ok()?.trim().to_owned())
}

/// Used and total memory in MiB. What the kernel would give back at once does
/// not count as used.
fn memory() -> (u64, u64) {
    let text = fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let value = |name: &str| -> u64 {
        let line = text.lines().find_map(|line| line.strip_prefix(name));
        let number = line.and_then(|line| line.split_whitespace().next());
        number.and_then(|number| number.parse().ok()).unwrap_or(0)
    };
    let total = value("MemTotal:");
    let free = value("MemAvailable:");
    (total.saturating_sub(free) / 1024, total / 1024)
}

/// Busy and total time of all cores since the start of the server.
fn processor() -> Option<(u64, u64)> {
    times(&fs::read_to_string("/proc/stat").ok()?)
}

fn times(text: &str) -> Option<(u64, u64)> {
    let words = text.lines().next()?.strip_prefix("cpu ")?;
    // Guests are contained in the first two already.
    let numbers = words.split_whitespace().take(8);
    let numbers: Vec<u64> = numbers.filter_map(|word| word.parse().ok()).collect();
    let total = numbers.iter().sum();
    // Waiting for a disk is not being busy.
    let idle = numbers.get(3)? + numbers.get(4)?;
    Some((total - idle, total))
}

fn latest() -> BTreeMap<String, Now> {
    let latest: Option<Latest> = read("latest");
    let latest = latest.filter(|latest| latest.at + PRESENT > now());
    latest.map(|latest| latest.all).unwrap_or_default()
}

fn points(name: &str) -> Vec<Point> {
    read(name).unwrap_or_default()
}

fn read<T: serde::de::DeserializeOwned>(name: &str) -> Option<T> {
    serde_json::from_slice(&fs::read(file(name)).ok()?).ok()
}

fn write(name: &str, data: &impl Serialize) -> Result<(), Failure> {
    let what = "cannot note the use";
    fs::create_dir_all(place()).or_fail(ErrorCode::Unavailable, what)?;
    let data = serde_json::to_vec(data).or_fail(ErrorCode::Invalid, what)?;
    store(&file(name), &data).or_fail(ErrorCode::Unavailable, what)
}

fn file(name: &str) -> PathBuf {
    place().join(format!("{name}.json"))
}

fn place() -> PathBuf {
    Path::new(RUN).join("usage")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_of_the_processor_is_read() {
        let text = "cpu  10 5 5 70 10 0 0 0 0 0\ncpu0 1 1 1 1\n";
        assert_eq!(times(text), Some((20, 100)));
        assert_eq!(times("nonsense"), None);
    }

    #[test]
    fn a_share_is_rounded_and_never_fails() {
        assert_eq!(share(5, 0), 0);
        assert_eq!(share(1, 3), 33);
        assert_eq!(share(3, 2), 150);
    }

    #[test]
    fn a_new_run_begins_at_nothing() {
        let mut meter = Meter::default();
        assert_eq!(meter.cube("web-1".to_owned(), 5_000_000), 0);
        assert_eq!(meter.cube("web-2".to_owned(), 9_000_000), 0);
    }
}
