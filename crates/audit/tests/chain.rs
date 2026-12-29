//! Writes an audit and then tampers with it.
#![allow(clippy::unwrap_used)] // Helpers in this file are used by tests only.

use std::fs;
use std::path::PathBuf;

use qf_audit::{Audit, Entry, Journal, Step};

struct Folder(PathBuf);

impl Folder {
    fn new(test: &str) -> Self {
        let name = format!("qf-audit-{test}-{}", std::process::id());
        Self(std::env::temp_dir().join(name))
    }

    fn first(&self) -> PathBuf {
        self.0.join("00000001.jsonl")
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn write(audit: &Audit, targets: &[&str]) {
    for target in targets {
        let entry = Entry {
            actor: "admin".to_owned(),
            action: "start-cube".to_owned(),
            target: (*target).to_owned(),
            order: String::new(),
            step: Step::Done,
            detail: "two\nlines".to_owned(),
        };
        audit.record(entry).unwrap();
    }
}

#[test]
fn the_chain_continues_across_a_restart() {
    let folder = Folder::new("restart");
    write(&Audit::open(&folder.0).unwrap(), &["a", "b"]);
    let audit = Audit::open(&folder.0).unwrap();
    write(&audit, &["c"]);
    let reading = audit.read(1000).unwrap();
    let numbers: Vec<u64> = reading.lines.iter().map(|line| line.number).collect();
    assert_eq!(numbers, [1, 2, 3]);
    assert!(reading.damage.is_empty(), "{:?}", reading.damage);
}

#[test]
fn a_changed_or_missing_entry_is_noticed() {
    for (test, change) in [
        (
            "changed",
            (|text| text.replacen("\"b\"", "\"x\"", 1)) as fn(String) -> String,
        ),
        ("missing", |text| {
            let mut lines: Vec<&str> = text.lines().collect();
            lines.remove(1);
            lines.join("\n") + "\n"
        }),
    ] {
        let folder = Folder::new(test);
        let audit = Audit::open(&folder.0).unwrap();
        write(&audit, &["a", "b", "c"]);
        let text = fs::read_to_string(folder.first()).unwrap();
        fs::write(folder.first(), change(text)).unwrap();
        assert_eq!(audit.read(1000).unwrap().damage.len(), 1, "{test}");
    }
}

#[test]
fn half_a_line_after_a_power_failure_stays_visible_and_blocks_nothing() {
    let folder = Folder::new("half");
    write(&Audit::open(&folder.0).unwrap(), &["a", "b"]);
    let text = fs::read_to_string(folder.first()).unwrap();
    fs::write(folder.first(), &text[..text.len() - 20]).unwrap();
    let audit = Audit::open(&folder.0).unwrap();
    write(&audit, &["c"]);
    let reading = audit.read(1000).unwrap();
    assert_eq!(reading.lines.len(), 2);
    assert_eq!(reading.damage, ["00000001.jsonl line 2 is not readable"]);
}

#[test]
fn moving_keeps_every_entry_and_survives_a_restart() {
    let (home, to) = (Folder::new("home"), Folder::new("moved"));
    fs::create_dir(&to.0).unwrap();
    write(&Audit::open(&home.0).unwrap(), &["a"]);
    let audit = Audit::open(&home.0).unwrap();
    write(&audit, &["b"]);
    assert_eq!(audit.relocate(&to.0).unwrap(), None);
    assert!(!home.first().exists() && to.first().exists());
    write(&audit, &["c"]);
    drop(audit);
    let audit = Audit::open(&home.0).unwrap();
    write(&audit, &["d"]);
    let reading = audit.read(1000).unwrap();
    let targets: Vec<_> = reading
        .lines
        .iter()
        .map(|line| &line.entry.target)
        .collect();
    assert_eq!(targets, ["a", "b", "c", "d"]);
    assert!(reading.damage.is_empty(), "{:?}", reading.damage);

    // Without the disk, no second audit begins.
    drop(audit);
    let away = to.0.with_extension("away");
    fs::rename(&to.0, &away).unwrap();
    assert!(Audit::open(&home.0).is_err());
    assert!(!to.0.exists());
    fs::rename(&away, &to.0).unwrap();
    assert!(Audit::open(&home.0).is_ok());
}

#[test]
fn a_move_that_fails_changes_nothing() {
    let (home, to) = (Folder::new("stays"), Folder::new("occupied"));
    write(&Audit::open(&to.0).unwrap(), &["foreign"]);
    let audit = Audit::open(&home.0).unwrap();
    write(&audit, &["a"]);
    assert!(audit.relocate(&to.0).is_err());
    assert!(audit.relocate(&to.0.join("missing")).is_err());
    write(&audit, &["b"]);
    assert_eq!(audit.read(1000).unwrap().total, 2);
    assert_eq!(Audit::open(&to.0).unwrap().read(1000).unwrap().total, 1);
}
