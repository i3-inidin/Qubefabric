//! `qf-host`, the only service that runs with root rights.
//!
//! It is started by the system together with the server, without anybody signing
//! in. It starts the other services with a user number of their own, starts them
//! again if they end, and runs the helper `qf-runtime` for `qf-api`.
//!
//! Running Cubes do not depend on it: if it ends, they continue.
//!
//! With `--without-chip` it leaves the security chip alone.
//!
//! It also keeps two helpers running: one starts Cubes again, the other one runs
//! the gateway to the internet. The latter survives a restart of the services.
//!
//! A newer version takes its place with `qf-setup update`.

mod helper;
mod place;
mod start;

use std::io::Write;
use std::process::ExitCode;

use qf_service::{Service, answer};
use qf_types::{ErrorCode, Failure};

fn main() -> ExitCode {
    match run() {
        Ok(never) => never,
        Err(failure) => {
            let _ = writeln!(std::io::stderr(), "qf-host: {failure}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<ExitCode, Failure> {
    if !rustix::process::geteuid().is_root() {
        return Err(Failure::new(ErrorCode::Denied, "root rights are needed"));
    }
    let chip = std::env::args_os()
        .nth(1)
        .is_none_or(|word| word != "--without-chip");
    let _lock = place::prepare()?;
    // Data and logs may lie on partitions. Whatever does not open is tried again later.
    start::open_partitions()?;
    let own = place::listen(Service::Host)?;
    for service in Service::STARTED {
        start::keep_running(service, place::listen(service)?, chip)?;
    }
    start::keep_helping("watch")?;
    start::keep_helping("gateway")?;
    answer(&own, Service::Host, &[Service::Api], |_, errand| {
        helper::run(&errand)
    })
}
