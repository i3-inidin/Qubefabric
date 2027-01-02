//! The table of partitions on a disk.

use std::fs;
use std::path::Path;
use std::thread::sleep;
use std::time::Duration;

use qf_service::{DATA, store};
use qf_types::{ErrorCode, Failure, OrFail, now};
use serde_json::Value;

use crate::device::{Device, LEAST};
use crate::tools::{feed, run, settle};

/// The kernel counts in these, whatever the disk does.
pub(crate) const SECTOR: u64 = 512;
/// Partitions begin at full MiB. Disks are fast this way.
const STEP: u64 = 1024 * 1024 / SECTOR;
/// At its end, a disk has a copy of the table.
const COPY: u64 = 40;
/// Kind of a partition that belongs to LVM, in new and in old tables.
const KINDS: [&str; 2] = ["E6D6D379-F507-44C2-A23C-238F2A3DF928", "8e"];
/// What others find in the table.
const NAME: &str = "qubefabric";

/// Parts of a disk without a partition: where each one begins, and its sectors.
pub(crate) fn gaps(taken: &[(u64, u64)], sectors: u64, old: bool) -> Vec<(u64, u64)> {
    let mut taken = taken.to_vec();
    taken.sort_unstable();
    let most = if old { u64::from(u32::MAX) } else { u64::MAX };
    let end = sectors.saturating_sub(COPY).min(most);
    taken.push((end, 0));
    let mut gaps = Vec::new();
    let mut from = STEP;
    for (start, length) in taken {
        let begin = from.next_multiple_of(STEP);
        let length_free = (start.min(end) / STEP * STEP).saturating_sub(begin);
        if length_free * SECTOR >= LEAST {
            gaps.push((begin, length_free));
        }
        from = from.max(start + length);
    }
    gaps
}

/// Makes a partition of a free part. Everything else stays as it is, and the disk
/// may be in use. Returns its device.
pub(crate) fn cut(disk: &Device, start: u64, bytes: u64) -> Result<String, Failure> {
    let path = disk.path.as_str();
    keep_copy(path)?;
    let kernel = path.trim_start_matches("/dev/");
    let size = fs::read_to_string(format!("/sys/block/{kernel}/queue/logical_block_size"));
    let size = size.ok().and_then(|text| text.trim().parse().ok());
    // The table counts in the sectors of the disk.
    let factor = size.unwrap_or(SECTOR).max(SECTOR) / SECTOR;
    let (begin, count) = (start / factor, bytes / SECTOR / factor);
    let gentle = ["--no-reread", "--no-tell-kernel"];
    let new = disk.table.as_deref() == Some("gpt");
    let table = read(path)?;
    if overlaps(&table, begin, count) {
        let text = format!("somebody has made a partition on {path} meanwhile. Nothing was changed");
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    let last = table["partitiontable"]["lastlba"].as_u64();
    if new && last.is_some_and(|last| last < begin + count) {
        // The disk was copied from a smaller one, and its table ends too early.
        let mut words = gentle.to_vec();
        words.extend(["--relocate", "gpt-bak-std", path]);
        run("sfdisk", &words)?;
    }
    let line = if new {
        format!(
            "start={begin}, size={count}, type={}, name=\"{NAME}\"\n",
            KINDS[0]
        )
    } else {
        format!("start={begin}, size={count}, type={}\n", KINDS[1])
    };
    let mut words = vec!["--append", "--wipe-partitions", "always"];
    words.extend(gentle);
    words.push(path);
    feed("sfdisk", &words, &line)?;
    let node = parts(&read(path)?)
        .into_iter()
        .find_map(|(node, at, _)| (at == begin).then_some(node));
    let node = node.ok_or_else(|| {
        let text = format!("the new partition does not appear in the table of {path}");
        Failure::new(ErrorCode::UnknownOutcome, text)
    })?;
    run("partx", &["--add", "--nr", number(path, &node), path])?;
    for _ in 0..50 {
        settle();
        if Path::new(&node).exists() {
            return Ok(node);
        }
        sleep(Duration::from_millis(100));
    }
    let text = format!("the system does not show the new partition {node}. Restart the server");
    Err(Failure::new(ErrorCode::UnknownOutcome, text))
}

/// Removes a partition that [`cut`] has made. Others stay.
pub(crate) fn uncut(disk: &str, node: &str) -> Result<bool, Failure> {
    let own = parts(&read(disk)?)
        .iter()
        .any(|(path, _, name)| path == node && name == NAME);
    if own {
        keep_copy(disk)?;
        let number = number(disk, node);
        let words = ["--no-reread", "--no-tell-kernel", "--delete", disk, number];
        run("sfdisk", &words)?;
        run("partx", &["--delete", "--nr", number, disk])?;
        settle();
    }
    Ok(own)
}

fn read(disk: &str) -> Result<Value, Failure> {
    let text = run("sfdisk", &["--json", disk])?;
    serde_json::from_str(&text).or_fail(ErrorCode::Unavailable, "cannot read the partitions")
}

/// Whether a partition lies in this part of the disk already.
fn overlaps(table: &Value, begin: u64, count: u64) -> bool {
    let list = table["partitiontable"]["partitions"].as_array();
    list.into_iter().flatten().any(|one| {
        let (start, size) = (one["start"].as_u64(), one["size"].as_u64());
        // What cannot be read counts as taken.
        let (Some(start), Some(size)) = (start, size) else {
            return true;
        };
        start < begin + count && begin < start + size
    })
}

/// Device, start and name of each partition.
fn parts(table: &Value) -> Vec<(String, u64, String)> {
    let list = table["partitiontable"]["partitions"].as_array();
    let list = list.into_iter().flatten();
    list.filter_map(|one| {
        let name = one["name"].as_str().unwrap_or_default().to_owned();
        Some((
            one["node"].as_str()?.to_owned(),
            one["start"].as_u64()?,
            name,
        ))
    })
    .collect()
}

/// `4` of `/dev/sda4` and of `/dev/nvme0n1p4`.
fn number<'a>(disk: &str, node: &'a str) -> &'a str {
    let rest = node.strip_prefix(disk).unwrap_or(node);
    rest.trim_start_matches('p')
}

/// Whoever wants to undo a change by hand finds the former table here.
fn keep_copy(disk: &str) -> Result<(), Failure> {
    let what = "cannot keep a copy of the partition table";
    let table = run("sfdisk", &["--dump", disk])?;
    let folder = Path::new(DATA).join("partition-tables");
    fs::create_dir_all(&folder).or_fail(ErrorCode::Unavailable, what)?;
    let name = disk.trim_start_matches("/dev/").replace('/', "-");
    let file = folder.join(format!("{name}-{}", now()));
    store(&file, table.as_bytes()).or_fail(ErrorCode::Unavailable, what)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GIB: u64 = 1024 * 1024 * 1024 / SECTOR;

    #[test]
    fn free_parts_are_found_between_others() {
        let all = 100 * GIB;
        assert_eq!(gaps(&[], all, false), [(STEP, all - 2 * STEP)]);
        let taken = [(50 * GIB, 10 * GIB), (STEP, 20 * GIB)];
        let wanted = [
            (STEP + 20 * GIB, 30 * GIB - STEP),
            (60 * GIB, 40 * GIB - STEP),
        ];
        assert_eq!(gaps(&taken, all, false), wanted);
        // Too little, and nothing.
        assert!(gaps(&[(STEP, all - GIB)], all, false).is_empty());
        assert!(gaps(&[(STEP, 2 * all)], all, false).is_empty());
    }

    #[test]
    fn partitions_are_named_in_two_ways() {
        assert_eq!(number("/dev/sda", "/dev/sda4"), "4");
        assert_eq!(number("/dev/nvme0n1", "/dev/nvme0n1p12"), "12");
    }
}
