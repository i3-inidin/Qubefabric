//! How fast a Cube may use the disk and the network.

use std::fs;
use std::os::unix::fs::MetadataExt;

use qf_service::DATA;
use qf_types::{ErrorCode, Failure, OrFail};
use rustix::fs::{major, minor};

use crate::group::limit_disk;
use crate::manifest::Manifest;

/// What a manifest allows, in bytes per second and for each direction.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Limits {
    disk: Option<u64>,
    pub(crate) network: Option<u64>,
    /// For one of the two files with its output, in bytes.
    pub(crate) output: Option<u64>,
}

impl Limits {
    pub(crate) fn of(manifest: Option<&Manifest>) -> Self {
        let Some(manifest) = manifest else {
            return Self::default();
        };
        let disk = manifest.disk_mib_per_second;
        let network = manifest.network_mbit_per_second;
        Self {
            output: manifest
                .output_mib
                .map(|limit| u64::from(limit) * 1024 * 1024 / 2),
            disk: disk.map(|limit| u64::from(limit) * 1024 * 1024),
            // Networks count bits, and a million of them.
            network: network.map(|limit| u64::from(limit) * 1_000_000 / 8),
        }
    }

    /// Lets the kernel slow a prepared run down.
    pub(crate) fn slow_disk(self, instance: &str) -> Result<(), Failure> {
        let Some(limit) = self.disk else {
            return Ok(());
        };
        let what = "the disk of this server cannot be limited, please leave diskMibPerSecond out";
        let line = disk().map(|disk| format!("{disk} rbps={limit} wbps={limit}"));
        line.and_then(|line| limit_disk(instance, &line))
            .or_fail(ErrorCode::Unavailable, what)
    }
}

/// Number of the disk with the data of all Cubes. The kernel limits whole disks and
/// not parts of them.
fn disk() -> std::io::Result<String> {
    let device = fs::metadata(DATA)?.dev();
    let number = format!("{}:{}", major(device), minor(device));
    let place = format!("/sys/dev/block/{number}");
    if fs::exists(format!("{place}/partition"))? {
        return Ok(fs::read_to_string(format!("{place}/../dev"))?
            .trim()
            .to_owned());
    }
    fs::metadata(place)?;
    Ok(number)
}
