//! Starts exactly one bound instance of a Cube, observes and stops it.
//!
//! Four rules shape this module:
//!
//! - **No start without a manifest.** It says what the Cube may use.
//! - **No start without approval and identity.** The image must be signed by a
//!   trusted key, and every run gets an identity of its own.
//! - **The real state counts.** Every answer about a Cube is derived from the
//!   process itself, not only from what was written down earlier.
//! - **A timeout is not an end.** Stopping only succeeds once the end of this
//!   very process has been proven through its handle.
//!
//! Who may give an order is not decided here, but in front of it.
//!
//! A Cube that is supposed to run is started again when its program has ended and
//! when the server was restarted, see [`watch()`].
//!
//! A new version replaces a running Cube once nobody is connected to it any more,
//! see [`order_update()`].
//!
//! While the logs cannot be written, no Cube runs, see [`Logs`].
//!
//! Folders of a Cube are lost when it ends, except for its volumes, see
//! `qf-volume`.
//!
//! The network of a Cube is empty except for its endpoint, see [`refresh()`].
//! The way to the internet leads through a gateway, see [`keep_gateway()`].

mod admission;
mod allowance;
mod bundle;
mod cleanup;
mod command;
mod cube;
mod door;
mod endpoint;
mod extension;
mod files;
mod gateway;
mod given;
mod group;
mod guard;
mod health;
mod inside;
mod keeper;
mod label;
mod limits;
mod log;
mod machine;
mod manifest;
mod network;
mod notice;
mod post;
mod preview;
mod process;
mod quarantine;
mod record;
mod refresh;
mod remove;
mod room;
mod runc;
mod schedule;
mod seccomp;
mod settings;
mod spec;
mod start;
mod status;
mod stock;
mod stop;
mod supervise;
mod unpack;
mod update;
mod user;
mod version;
mod wanted;
mod watch;

pub use admission::{Admission, Papers, Run};
pub use allowance::{Allowance, gateway_age, gateway_use, restart_gateway};
pub use command::{
    Wish, attend_command, cancel_command, has_command, order_command, preview_cancel_command,
    preview_command,
};
pub use cube::{Cube, STOCK};
pub use extension::{Extends, Shared};
pub use files::Given;
pub use gateway::{
    end_gateway, gateway_problem, has_gateway, internet_log, keep_gateway, next_gateway,
};
pub use given::{Safe, Use};
pub use health::{Check, Condition, Health};
pub use label::Label;
pub use machine::{Changes, Machine, has_support, press, screen};
pub use manifest::Manifest;
pub use notice::{Sign, signs};
pub use preview::{preview_start, preview_stop, revision};
pub use quarantine::{
    Measure, Quarantine, confine, preview_confine, preview_release, quarantine, release,
};
pub use refresh::{Refreshed, refresh};
pub use remove::{removable, remove};
pub use room::{ENOUGH, Level, Logs, Room, halted, space};
pub use schedule::{Planned, Schedule, planned};
pub use settings::write_settings;
pub use start::{adopt, resume, start};
pub use status::{Consumed, Report, State, consumed, status};
pub use stock::copy_image;
pub use stop::{Stopped, stop};
pub use supervise::supervise;
pub use update::{
    Pending, Target, Window, cancel, clear_window, describe as describe_updates, force,
    job_revision, order_back, order_restart, order_update, pending, preview_back, preview_cancel,
    preview_force, preview_prolong, preview_restart, preview_update, preview_window, prolong,
    renew, set_window, window,
};
pub use version::outdated;
pub use wanted::{
    manifest_of as manifest, manifests_in_use, output, output_files, recorded_commands,
};
pub use watch::{shut_down, watch};
