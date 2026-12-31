//! Guesses from the files of an image what its program needs.
//!
//! Many images are made to begin as root, to prepare their folders and to become
//! another user then. A Cube allows none of that. It needs to know the user and
//! the folders in advance, and most images give them away.

use serde::{Deserialize, Serialize};

use crate::acceptance::is_plain;
use crate::image::Defaults;
use crate::layout::{Kind, Layout, USERS};
use crate::reference::Reference;

/// Most folders that are named.
const MOST: usize = 10;
/// Users that come with a distribution and belong to no program of the image.
const USUAL: [&str; 38] = [
    "root",
    "daemon",
    "bin",
    "sys",
    "sync",
    "games",
    "man",
    "lp",
    "mail",
    "news",
    "uucp",
    "proxy",
    "www-data",
    "backup",
    "list",
    "irc",
    "gnats",
    "_apt",
    "nobody",
    "adm",
    "shutdown",
    "halt",
    "operator",
    "ftp",
    "sshd",
    "at",
    "squid",
    "xfs",
    "cyrus",
    "vpopmail",
    "ntp",
    "smmsp",
    "guest",
    "postmaster",
    "cron",
    "svn",
    "toor",
    "messagebus",
];
/// Folders that belong to the distribution.
const SYSTEM: [&str; 34] = [
    "proc",
    "sys",
    "dev",
    "etc",
    "boot",
    "bin",
    "sbin",
    "lib",
    "lib64",
    "root",
    "tmp",
    "run/lock",
    "run/secrets",
    "usr/bin",
    "usr/sbin",
    "usr/lib",
    "usr/libexec",
    "usr/include",
    "usr/src",
    "usr/share",
    "var/tmp",
    "var/lock",
    "var/mail",
    "var/spool",
    "var/empty",
    "var/lib/apt",
    "var/lib/apk",
    "var/lib/dpkg",
    "var/lib/systemd",
    "var/lib/misc",
    "var/cache/apt",
    "var/cache/debconf",
    "var/cache/ldconfig",
    "var/log/apt",
];
/// Folders with these names are written to, wherever they are.
const WRITTEN: [&str; 11] = [
    "log", "logs", "tmp", "temp", "cache", "run", "data", "config", "sessions", "uploads", "state",
];

/// What the files of an image give away. All of it are guesses.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Hints {
    /// The user made for its program, if the image itself names none but root.
    pub user: Option<String>,
    /// Empty folders to which it probably writes, besides those it names itself.
    pub folders: Vec<String>,
    /// Folders that it names itself, but in which it brings files along.
    pub filled: Vec<String>,
    /// Variables for which its start script also accepts a file, as `NAME_FILE`.
    pub variables: Vec<String>,
}

struct User<'a> {
    name: &'a str,
    number: u64,
}

impl Layout {
    /// Looks for everything that can be guessed. `source` is the name of the image.
    pub(crate) fn hints(&self, source: &str, defaults: &Defaults) -> Hints {
        let named: Vec<&str> = defaults
            .folders
            .iter()
            .map(|folder| folder.trim_matches('/'))
            .collect();
        let users = self.users();
        let own = defaults.user.split(':').next().unwrap_or_default();
        let chosen = match own {
            "" | "root" | "0" => self.choose(&users, source, &named),
            _ => None,
        };
        let known = || users.iter().find(|user| user.name == own);
        let number = match chosen {
            Some(user) => user.number,
            None => own
                .parse()
                .unwrap_or_else(|_| known().map_or(0, |user| user.number)),
        };
        let whole = |path: &str| format!("/{path}");
        let filled = named.iter().filter(|folder| !self.is_empty(folder));
        let mut hints = Hints {
            user: chosen.map(|user| user.name.to_owned()),
            folders: self.written(number, &named),
            filled: filled.map(|folder| whole(folder)).collect(),
            variables: self.variables(),
        };
        // They are shown to people.
        hints.user.take_if(|user| !is_plain(user));
        hints.folders.retain(|folder| is_plain(folder));
        hints.filled.retain(|folder| is_plain(folder));
        hints
    }

    fn users(&self) -> Vec<User<'_>> {
        let list = self.texts.get(USERS).map_or("", String::as_str);
        let lines = list.lines().filter_map(|line| {
            let mut fields = line.split(':');
            let (name, number) = (fields.next()?, fields.nth(1)?.parse().ok()?);
            Some(User { name, number })
        });
        lines.collect()
    }

    /// The user that owns what the program needs, or has the name of the image.
    fn choose<'a>(
        &self,
        users: &'a [User<'a>],
        source: &str,
        named: &[&str],
    ) -> Option<&'a User<'a>> {
        let image = Reference::parse(source).map(|reference| reference.name);
        let image = image.unwrap_or_default();
        let image = image.rsplit('/').next().unwrap_or_default();
        let owned = |user: &User<'_>| {
            let folders = self.entries.iter();
            let own = folders.filter(|(path, kind)| kind.is_of(user.number) && !is_system(path));
            own.count()
        };
        let owns = |user: &User<'_>, folder: &str| {
            let kind = self.entries.get(folder);
            kind.is_some_and(|kind| kind.is_of(user.number))
        };
        let fits = |user: &&User<'_>| {
            let usual = USUAL.contains(&user.name) || user.name.starts_with("systemd-");
            // This one is used by many images that bring no user of their own.
            let shared = user.name == "www-data" && owned(user) > 0;
            (1..65_534).contains(&user.number) && (!usual || shared)
        };
        users.iter().filter(fits).max_by_key(|user| {
            let alike = image.contains(user.name) || user.name.contains(image);
            (
                named.iter().any(|folder| owns(user, folder)),
                alike && !image.is_empty(),
                owned(user),
            )
        })
    }

    /// Empty folders to which the program of this user probably writes.
    fn written(&self, user: u64, named: &[&str]) -> Vec<String> {
        let mut found: Vec<&str> = Vec::new();
        for (path, kind) in &self.entries {
            let Kind::Folder { owner, mode, layer } = *kind else {
                continue;
            };
            let mut others = found.iter().chain(named);
            if path == "run"
                || is_system_but_for_locks(path)
                || others.any(|other| overlap(path, other))
                || !self.is_empty(path)
            {
                continue;
            }
            let own = user != 0 && owner == user;
            let everybody = mode & 0o002 != 0;
            if own || everybody || path.starts_with("run/") || (layer > 0 && is_written(path)) {
                found.push(path);
            }
        }
        found.truncate(MOST);
        // Many programs leave their number there. A folder in it must stay visible.
        if !found.iter().chain(named).any(|path| overlap(path, "run")) {
            found.push("run");
        }
        found.iter().map(|path| format!("/{path}")).collect()
    }

    /// Official images read a variable with `file_env NAME`, which looks for
    /// `NAME_FILE` as well.
    fn variables(&self) -> Vec<String> {
        let scripts = self.texts.iter().filter(|(path, _)| *path != USERS);
        let lines = scripts.flat_map(|(_, text)| text.lines());
        let lines = lines.filter(|line| !line.trim_start().starts_with('#'));
        let names = lines.filter_map(|line| {
            let name = line.split_once("file_env ")?.1.split_whitespace().next()?;
            let name = name.trim_matches(['"', '\'', ';']);
            let clean =
                |byte: u8| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_';
            let fits = (3..=64).contains(&name.len()) && name.bytes().all(clean);
            fits.then(|| name.to_owned())
        });
        let mut all: Vec<String> = Vec::new();
        for name in names {
            if !all.contains(&name) {
                all.push(name);
            }
        }
        all
    }
}

/// Whether it is this folder or lies in it.
fn within(path: &str, folder: &str) -> bool {
    let rest = path.strip_prefix(folder);
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// Whether one of them lies in the other one, or both are the same.
fn overlap(one: &str, other: &str) -> bool {
    within(one, other) || within(other, one)
}

fn is_system(path: &str) -> bool {
    SYSTEM.iter().any(|folder| within(path, folder))
}

/// Programs have folders of their own among the locks.
fn is_system_but_for_locks(path: &str) -> bool {
    is_system(path) && !path.starts_with("run/lock/")
}

fn is_written(path: &str) -> bool {
    let places = ["var/cache/", "var/lib/", "var/log/"];
    let last = path.rsplit('/').next().unwrap_or_default();
    places.iter().any(|place| path.starts_with(place))
        || (WRITTEN.contains(&last) && path.split('/').count() <= 5)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEBIAN: &str = "root:x:0:0:root:/root:/bin/bash\nwww-data:x:33:33::/var/www:/x\n\
                          _apt:x:42:65534::/nonexistent:/x\nnobody:x:65534:65534::/x:/x\n";

    /// The lowest layer of every image here.
    fn distribution(users: &str) -> Layout {
        let list = format!("{DEBIAN}{users}");
        Layout::default().with(
            &[
                ("etc/", 0, 0o755),
                ("etc/passwd", 0, 0o644),
                ("run/", 0, 0o755),
                ("run/lock/", 0, 0o1777),
                ("tmp/", 0, 0o1777),
                ("var/cache/apt/archives/partial/", 42, 0o700),
                ("var/lib/misc/", 0, 0o755),
            ],
            &[(USERS, &list)],
        )
    }

    fn defaults(user: &str, folders: &[&str]) -> Defaults {
        Defaults {
            user: user.to_owned(),
            folders: folders.iter().map(|&folder| folder.to_owned()).collect(),
            ..Defaults::default()
        }
    }

    #[test]
    fn a_web_server_that_wants_to_begin_as_root() {
        let layout = distribution("nginx:x:101:101:nginx:/nonexistent:/bin/false\n").with(
            &[
                ("var/cache/nginx/", 0, 0o755),
                ("var/log/nginx/", 0, 0o755),
                ("var/log/nginx/access.log", 0, 0o777),
                ("usr/share/nginx/html/index.html", 0, 0o644),
            ],
            &[],
        );
        let hints = layout.hints("docker.io/library/nginx:1.29", &defaults("", &[]));
        assert_eq!(hints.user.as_deref(), Some("nginx"));
        assert_eq!(hints.folders, ["/var/cache/nginx", "/run"]);
        assert!(hints.filled.is_empty() && hints.variables.is_empty());
    }

    #[test]
    fn a_database_with_a_password() {
        let script = "# usage: file_env VAR [DEFAULT]\n\tfile_env 'POSTGRES_PASSWORD'\n\
                      \tfile_env 'POSTGRES_USER' 'postgres'\n\tfile_env \"$var\"\n";
        let layout = distribution("postgres:x:999:999::/var/lib/postgresql:/bin/bash\n").with(
            &[
                ("var/lib/postgresql/", 999, 0o1777),
                ("run/postgresql/", 999, 0o3777),
            ],
            &[("usr/local/bin/docker-entrypoint.sh", script)],
        );
        let named = defaults("", &["/var/lib/postgresql"]);
        let hints = layout.hints("postgres:18", &named);
        assert_eq!(hints.user.as_deref(), Some("postgres"));
        assert_eq!(hints.folders, ["/run/postgresql"]);
        assert!(hints.filled.is_empty());
        assert!(hints.variables.contains(&"POSTGRES_PASSWORD".to_owned()));
        assert!(!hints.variables.iter().any(|name| name.contains('$')));
    }

    #[test]
    fn a_shared_user_only_counts_if_something_belongs_to_it() {
        let site = [
            ("var/www/html/", 33, 0o1777),
            ("run/apache2/", 0, 0o1777),
            ("run/lock/apache2/", 0, 0o1777),
        ];
        let named = defaults("", &["/var/www/html"]);
        let hints = distribution("").with(&site, &[]).hints("wordpress", &named);
        assert_eq!(hints.user.as_deref(), Some("www-data"));
        assert_eq!(hints.folders, ["/run/apache2", "/run/lock/apache2"]);
        let hints = distribution("").hints("traefik", &defaults("", &[]));
        assert_eq!(hints.user, None);
        assert_eq!(hints.folders, ["/run"]);
    }

    #[test]
    fn a_user_that_the_image_names_stays() {
        let layout = distribution("grafana:x:472:0::/home/grafana:/x\n").with(
            &[
                ("var/lib/grafana/", 472, 0o777),
                ("var/lib/grafana/plugins/", 472, 0o777),
                ("srv/pages/", 472, 0o755),
                ("srv/pages/one", 472, 0o644),
            ],
            &[],
        );
        let hints = layout.hints("grafana/grafana", &defaults("472", &["/srv/pages/"]));
        assert_eq!(hints.user, None);
        assert_eq!(hints.folders, ["/var/lib/grafana", "/run"]);
        assert_eq!(hints.filled, ["/srv/pages"]);
    }
}
