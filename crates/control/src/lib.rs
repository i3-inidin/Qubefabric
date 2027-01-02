//! The only way to change something on the server.
//!
//! Every change takes the same path, whatever interface it comes from:
//!
//! 1. **Preview.** The person sees what would happen. Nothing changes yet.
//! 2. **Confirmation.** It is bound to exactly what was shown.
//! 3. **Check.** Session, role and proof are checked again, and the effects are
//!    determined anew. If anything differs, the person has to look again.
//! 4. **Audit, then effect.** What cannot be recorded does not happen. Only
//!    orders that make the server safer or quieter are exempt from that.
//!
//! A confirmed preview takes effect once. If its answer gets lost, a separate
//! question tells what became of it.

mod assist;
mod care;
mod control;
mod copies;
mod enter;
mod execution;
mod external;
mod lookup;
mod machine;
mod orders;
mod overview;
mod previews;
mod server;
mod settings;
mod site;
mod space;
mod views;

pub use control::Control;
pub use orders::{Executor, Outcome};
