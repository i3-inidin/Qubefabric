//! Whose files they are.
//!
//! A Cube can have other user numbers than when it wrote its volume, for example
//! after it came back from a backup on another server. The files then have to move
//! along, or its program could not open them any more.

use std::fs;
use std::io;
use std::os::unix::fs::{MetadataExt, lchown};
use std::path::{Path, PathBuf};

use qf_service::{CUBE_LIMIT, CUBE_USERS, FIRST_CUBE_USER};

/// Moves everything in this folder to the block of numbers that begins with
/// `first_user`. Does nothing if it is there already.
pub(crate) fn move_along(folder: &Path, first_user: u32) -> io::Result<()> {
    let data = folder.symlink_metadata()?;
    if moved(data.uid(), first_user).is_none() {
        return Ok(());
    }
    let mut open = vec![folder.to_path_buf()];
    while let Some(folder) = open.pop() {
        for entry in fs::read_dir(&folder)? {
            let path = entry?.path();
            // Links are not followed: a program of the Cube has made them.
            if path.symlink_metadata()?.is_dir() {
                open.push(path.clone());
            }
            give(path, first_user)?;
        }
    }
    // Last. After an interruption, all of it is done again.
    give(folder.to_path_buf(), first_user)
}

fn give(path: PathBuf, first_user: u32) -> io::Result<()> {
    let data = path.symlink_metadata()?;
    let user = moved(data.uid(), first_user);
    let group = moved(data.gid(), first_user);
    if user.is_none() && group.is_none() {
        return Ok(());
    }
    lchown(path, user, group)
}

/// The same number in the other block, or `None` if nothing changes. Numbers that
/// belong to no Cube stay.
fn moved(number: u32, first_user: u32) -> Option<u32> {
    let inside = number.checked_sub(FIRST_CUBE_USER)?;
    if inside / CUBE_USERS >= CUBE_LIMIT {
        return None;
    }
    let new = first_user + inside % CUBE_USERS;
    (new != number).then_some(new)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_numbers_of_cubes_move() {
        let second = FIRST_CUBE_USER + CUBE_USERS;
        assert_eq!(moved(FIRST_CUBE_USER + 70, second), Some(second + 70));
        assert_eq!(
            moved(second + 70, FIRST_CUBE_USER),
            Some(FIRST_CUBE_USER + 70)
        );
        assert_eq!(moved(second + 70, second), None);
        assert_eq!(moved(0, second), None);
        assert_eq!(moved(1000, second), None);
        let service = FIRST_CUBE_USER + CUBE_LIMIT * CUBE_USERS;
        assert_eq!(moved(service, second), None);
    }
}
