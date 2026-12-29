//! Finds the user a Cube's program runs as.

use std::fs;
use std::path::Path;

use qf_types::{ErrorCode, Failure};

use crate::unpack::USERS;

/// User and group numbers inside the Cube.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct User {
    pub(crate) user: u32,
    pub(crate) group: u32,
}

/// Resolves the image's `user[:group]` with the Cube's own files.
pub(crate) fn resolve(text: &str, root: &Path) -> Result<User, Failure> {
    let passwd = read_inside(root, "etc/passwd");
    let group = read_inside(root, "etc/group");
    resolve_in(text, &passwd, &group)
}

fn resolve_in(text: &str, passwd: &str, groups: &str) -> Result<User, Failure> {
    let (user, group) = match text.split_once(':') {
        Some((user, group)) => (user, Some(group)),
        None => (text, None),
    };
    let user = if user.is_empty() { "0" } else { user };
    // Lines: name:password:user:group:...
    let entry = lines(passwd).find(|line| line[0] == user || line.get(2) == Some(&user));
    let user_number = match (number(user), &entry) {
        (Some(number), _) => number,
        (None, Some(line)) => field(line, 2)?,
        (None, None) => return Err(unknown("user", user)),
    };
    let group_number = match group {
        None => entry.map_or(Ok(0), |line| field(&line, 3))?,
        Some(group) => match number(group) {
            Some(number) => number,
            // Lines: name:password:group:members
            None => lines(groups)
                .find(|line| line[0] == group)
                .ok_or_else(|| unknown("group", group))
                .and_then(|line| field(&line, 2))?,
        },
    };
    if user_number >= USERS || group_number >= USERS {
        return Err(Failure::new(
            ErrorCode::Invalid,
            "the image's user number is above 65535",
        ));
    }
    Ok(User {
        user: user_number,
        group: group_number,
    })
}

fn lines(text: &str) -> impl Iterator<Item = Vec<&str>> {
    text.lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| line.split(':').collect())
}

fn number(text: &str) -> Option<u32> {
    text.parse().ok()
}

fn field(line: &[&str], index: usize) -> Result<u32, Failure> {
    line.get(index)
        .and_then(|text| number(text))
        .ok_or_else(|| Failure::new(ErrorCode::Invalid, "the image's user list is damaged"))
}

fn unknown(kind: &str, name: &str) -> Failure {
    Failure::new(
        ErrorCode::Invalid,
        format!("the image does not know the {kind} {name:?}"),
    )
}

/// Reads a file of the Cube. A link that leaves the root counts as missing.
fn read_inside(root: &Path, relative: &str) -> String {
    let inside = || {
        let root = root.canonicalize().ok()?;
        let path = root.join(relative).canonicalize().ok()?;
        let usable = path.starts_with(&root) && path.is_file();
        usable.then(|| fs::read(path).ok()).flatten()
    };
    String::from_utf8_lossy(&inside().unwrap_or_default()).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PASSWD: &str = "root:x:0:0:root:/root:/bin/sh\nweb:x:101:102:web:/:/bin/false\n";
    const GROUPS: &str = "root:x:0:\nstaff:x:50:web\n";

    #[test]
    fn names_and_numbers_are_resolved() {
        for (text, user, group) in [
            ("", 0, 0),
            ("web", 101, 102),
            ("101", 101, 102),
            ("999", 999, 0),
            ("web:staff", 101, 50),
            ("7:8", 7, 8),
        ] {
            let expected = User { user, group };
            assert_eq!(
                resolve_in(text, PASSWD, GROUPS).unwrap(),
                expected,
                "{text}"
            );
        }
    }

    #[test]
    fn unknown_names_and_large_numbers_are_refused() {
        for text in ["nobody", "web:nobody", "65536", "1:65536"] {
            assert!(resolve_in(text, PASSWD, GROUPS).is_err(), "{text}");
        }
    }
}
