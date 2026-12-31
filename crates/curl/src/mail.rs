//! Hands a message to a mail server.

use std::path::Path;
use std::process::Command;

use qf_types::Failure;

use crate::{quote, run};

/// A message and its way.
pub struct Mail<'a> {
    /// Begins with `smtps://`, or with `smtp://` if encryption begins after the
    /// greeting. It is never sent without.
    pub server: &'a str,
    /// Name and password there.
    pub account: Option<(&'a str, &'a str)>,
    /// Address of the sender.
    pub from: &'a str,
    /// Addresses of those who get it.
    pub to: &'a [&'a str],
    /// File with the whole message.
    pub message: &'a Path,
    /// Only trusts the authority in this file. Otherwise those of the system.
    pub authority: Option<&'a Path>,
    /// User number for curl, if it is not to be that of the caller.
    pub user: Option<u32>,
}

/// Sends it.
///
/// # Errors
///
/// Fails with the reason if the server did not accept it.
pub fn mail(mail: &Mail<'_>) -> Result<(), Failure> {
    let mut settings = String::new();
    if let Some((name, password)) = mail.account {
        settings = format!("user = {}\n", quote(&format!("{name}:{password}")));
    }
    let mut curl = Command::new("/usr/bin/curl");
    curl
        // First, or it reads settings of the user.
        .arg("--disable")
        .args(["--config", "-", "--silent", "--show-error", "--ssl-reqd"])
        .args(["--proto", "=smtp,smtps"])
        .args(["--connect-timeout", "20", "--max-time", "120"])
        .args(["--url", mail.server, "--mail-from", mail.from]);
    for to in mail.to {
        curl.args(["--mail-rcpt", to]);
    }
    curl.arg("--upload-file").arg(mail.message);
    if let Some(authority) = mail.authority {
        curl.arg("--cacert").arg(authority);
    }
    run(curl, mail.user, &settings, || ()).map(drop)
}
