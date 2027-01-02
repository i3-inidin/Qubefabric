//! Runs the helper `qf-runtime`.

use std::io::Write;
use std::process::{Command, Stdio};

use qf_service::{Errand, Report};
use qf_types::{ErrorCode, Failure, OrFail};

use crate::start::sibling;

const WHAT: &str = "cannot run qf-runtime";

/// What `qf-api` may ask for. Everything else the helper can do is internal.
const ALLOWED: [&str; 135] = [
    "care",
    "care-set",
    "care-plan",
    "care-now",
    "care-install",
    "care-known",
    "cube-confine",
    "cube-release",
    "check",
    "start",
    "stop",
    "force-end",
    "cube-remove",
    "command-run",
    "command-cancel",
    "commands",
    "secret-set",
    "secret-remove",
    "secrets",
    "images",
    "image-fetch",
    "image-cancel",
    "image-accept",
    "image-remove",
    "status",
    "manifest",
    "output",
    "trust",
    "distrust",
    "trusted",
    "allow",
    "withdraw",
    "connections",
    "connection-log",
    "internet",
    "internet-allow",
    "internet-withdraw",
    "port-open",
    "port-close",
    "sites",
    "site-add",
    "site-certificate",
    "site-remove",
    "site-shape",
    "site-visitor",
    "site-visitor-remove",
    "site-authority",
    "address-set",
    "address-clear",
    "alerts",
    "alerts-set",
    "alerts-off",
    "alerts-test",
    "alerts-rules",
    "gateway-limit",
    "gateway-restart",
    "storage",
    "storage-set",
    "spaces",
    "space-take",
    "space-return",
    "partition-add",
    "partition-grow",
    "partition-mirror",
    "partition-repair",
    "partition-delete",
    "partition-use",
    "volume-move",
    "log-move",
    "kms",
    "kms-certificate",
    "kms-set",
    "volumes",
    "volume-delete",
    "server",
    "overview",
    "usage",
    "image",
    "suggest",
    "external",
    "external-sign-in",
    "external-confirm",
    "external-set",
    "external-off",
    "external-group",
    "external-group-off",
    "external-let-in",
    "external-unlink",
    "account-add",
    "account-roles",
    "account-key",
    "account-remove",
    "passkey-add",
    "passkey-remove",
    "cube-update",
    "cube-back",
    "server-restart",
    "updates",
    "update-force",
    "update-cancel",
    "update-continue",
    "window-set",
    "window-clear",
    "backups",
    "backup-set",
    "backup-off",
    "backup-now",
    "log-keep",
    "log-forward",
    "log-forward-off",
    "log-forward-test",
    "assist",
    "assist-ask",
    "assist-cancel",
    "assist-forget",
    "assist-set",
    "assist-off",
    "machine-screen",
    "machine-press",
    "guard-set",
    "guard-keep",
    "guard-harden",
    "system-look",
    "system-plan",
    "system-renew",
    "system-back",
    "system-packages",
    "system-cancel",
    "backup-cancel",
    "backup-scope",
    "backup-try",
    "cube-export",
    "cube-import",
    "export-delete",
    "restore",
];

/// Runs the helper once and returns what it says.
pub fn run(errand: &Errand) -> Result<Report, Failure> {
    let first = errand.words.first().map(String::as_str);
    if !first.is_some_and(|word| ALLOWED.contains(&word)) {
        return Err(Failure::new(ErrorCode::Denied, "unknown errand"));
    }
    let mut child = Command::new(sibling("qf-runtime")?)
        .args(&errand.words)
        .env_clear()
        .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
        .current_dir("/")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .or_fail(ErrorCode::Unavailable, WHAT)?;
    if let Some(mut stdin) = child.stdin.take() {
        // A helper that refuses early does not read its input.
        let _ = stdin.write_all(errand.input.as_bytes());
    }
    let output = child
        .wait_with_output()
        .or_fail(ErrorCode::UnknownOutcome, WHAT)?;
    let code = output
        .status
        .code()
        .and_then(|code| u8::try_from(code).ok());
    let Some(code) = code else {
        let text = "qf-runtime was interrupted, please check the state";
        return Err(Failure::new(ErrorCode::UnknownOutcome, text));
    };
    let text = if code == 0 {
        output.stdout
    } else {
        output.stderr
    };
    let text = String::from_utf8_lossy(&text).trim_end().to_owned();
    Ok(Report { code, text })
}
