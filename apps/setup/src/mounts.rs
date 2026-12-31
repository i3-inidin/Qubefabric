//! Releases what is still mounted below a folder before it is removed.
//!
//! gVisor mounts an empty network once for all of its Cubes and leaves it there.

use std::fs;
use std::path::{Path, PathBuf};

use qf_types::{ErrorCode, Failure, OrFail};
use rustix::mount::{UnmountFlags, unmount};

/// Releases everything mounted below this folder, but not the folder itself.
pub fn release(folder: &str) -> Result<(), Failure> {
    let list = fs::read_to_string("/proc/self/mountinfo");
    let list = list.or_fail(ErrorCode::Unavailable, "cannot list what is mounted")?;
    for place in below(&list, Path::new(folder)) {
        let what = format!("cannot release {}", place.display());
        unmount(&place, UnmountFlags::NOFOLLOW).or_fail(ErrorCode::Unavailable, &what)?;
    }
    Ok(())
}

/// The latest one comes first, because it may lie on top of an earlier one.
fn below(list: &str, folder: &Path) -> Vec<PathBuf> {
    let places = list.lines().filter_map(|line| line.split(' ').nth(4));
    let mut found: Vec<PathBuf> = places
        .map(PathBuf::from)
        .filter(|place| place != folder && place.starts_with(folder))
        .collect();
    found.reverse();
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_lies_below_is_released() {
        let list = "28 1 0:25 / /run rw - tmpfs tmpfs rw\n\
                    30 28 0:26 / /run/own rw - tmpfs tmpfs rw\n\
                    31 28 0:27 / /run/own-not rw - tmpfs tmpfs rw\n\
                    32 30 0:4 net:[1] /run/own/a/net rw shared:2 - nsfs nsfs rw\n\
                    33 32 0:4 net:[2] /run/own/a/net/b rw shared:2 - nsfs nsfs rw\n";
        let expected = ["/run/own/a/net/b", "/run/own/a/net"].map(PathBuf::from);
        assert_eq!(below(list, Path::new("/run/own")), expected);
    }
}
