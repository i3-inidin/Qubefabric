//! `qf-api`, the service that administrators talk to.
//!
//! It listens on a local socket that everybody on the server may open. What
//! somebody may do depends on their signatures alone, never on their user
//! number.
//!
//! **Not covered yet:** a user account of its own for this service, and its
//! start together with the server (step 1.5).

mod helper;
mod serve;

use std::fs::Permissions;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use qf_access::Role;
use qf_crypto::PublicKey;
use qf_login::Accounts;
use qf_types::{ErrorCode, Failure, Id, OrFail};

const DATA: &str = "/var/lib/qubefabric-prototype";

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect();
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let result = match words.as_slice() {
        ["serve"] => prepare().and_then(|()| serve::serve(accounts(), Path::new(DATA))),
        ["setup", name, key] => prepare().and_then(|()| setup(name, Path::new(key))),
        _ => Err(Failure::new(
            ErrorCode::Invalid,
            "usage: qf-api setup <account> <public key> | qf-api serve",
        )),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            let _ = writeln!(std::io::stderr(), "qf-api: {failure}");
            ExitCode::FAILURE
        }
    }
}

/// Creates the first administrator. They hold every role but must activate it
/// before use. One person is enough to run the server.
fn setup(name: &str, key: &Path) -> Result<(), Failure> {
    let id = Id::parse(name).or_fail(ErrorCode::Invalid, "account name")?;
    let pem = std::fs::read(key).or_fail(ErrorCode::Invalid, "public key")?;
    let roles = Role::ALL.map(Role::name);
    accounts().create_first(&id, &PublicKey::from_pem(&pem)?, &roles)?;
    let text = format!("created account {name} with the roles {}", roles.join(", "));
    writeln!(std::io::stdout(), "{text}").or_fail(ErrorCode::Unavailable, "cannot write")
}

fn accounts() -> Accounts {
    Accounts::new(PathBuf::from(DATA).join("accounts"))
}

/// Makes sure that the data folder exists. Others may pass through it, but not
/// look inside: the user of a Cube has to reach the Cube's file system.
fn prepare() -> Result<(), Failure> {
    if !rustix::process::geteuid().is_root() {
        return Err(Failure::new(ErrorCode::Denied, "root rights are needed"));
    }
    std::fs::create_dir_all(DATA)
        .and_then(|()| std::fs::set_permissions(DATA, Permissions::from_mode(0o711)))
        .or_fail(ErrorCode::Unavailable, "cannot use the data folder")
}
