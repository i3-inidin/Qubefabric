//! Starts the real `qf` program and checks what a script would see.

use std::process::{Command, Output};

#[allow(clippy::unwrap_used)] // helper used by tests only
fn qf(arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_qf"))
        .args(arguments)
        .output()
        .unwrap()
}

#[test]
fn version_goes_to_standard_output() {
    let output = qf(&["version"]);
    assert_eq!(output.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&output.stdout).contains("not released for operation"));
    assert!(output.stderr.is_empty());
}

#[test]
fn a_missing_function_fails_and_leaves_standard_output_empty() {
    let output = qf(&["cube", "start", "web-1"]);
    assert_eq!(output.status.code(), Some(3));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("not available yet"));
}

#[test]
fn a_dangerous_name_is_refused() {
    assert_eq!(qf(&["cube", "start", "../x"]).status.code(), Some(2));
}
