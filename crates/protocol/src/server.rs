//! Orders about the server itself: its software.

use serde::{Deserialize, Serialize};

/// What happens with the software of the server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "order",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ServerOrder {
    /// Looks for newer versions of Qubefabric and of the packages of the system.
    LookForSoftware {},
    /// Decides what happens with them every day.
    SetSoftwarePlan {
        /// About Qubefabric itself: `off`, `show` or `tell`.
        qubefabric: String,
        /// About the packages of the system: the same, or `install`.
        packages: String,
    },
    /// Builds and uses a newer version of Qubefabric.
    UpdateQubefabric {
        /// Name of the state of its source code that was found.
        commit: String,
    },
    /// Returns to the version before.
    ReturnQubefabric {},
    /// Installs the newer packages.
    InstallPackages {},
    /// Decides from when on something counts as a problem. `off` for not at all.
    SetAlertRules {
        /// Percent of the disk of the server.
        disk: String,
        /// Percent of its memory.
        memory: String,
        /// Percent of its processors.
        processor: String,
        /// Percent of the memory that a Cube may use.
        cube_memory: String,
        /// Minutes until somebody is told.
        after: String,
        /// Hours until they are told again.
        again: String,
    },
    /// Lets people ask a language model about this server.
    SetAssistant {
        /// Begins with `https://`, and ends before `/chat/completions`.
        address: String,
        /// Name of the model there.
        name: String,
        /// What the service asks for. Empty: the one from before, or none. **Secret.**
        key: String,
        /// The only certificate that vouches for the service, in PEM form. Empty: those
        /// of the system.
        authority: String,
        /// Whether the operator of this server runs it.
        own: bool,
    },
    /// Nobody can ask it any more.
    EndAssistant {},
    /// Decides how long entries of the audit are kept.
    KeepLogs {
        /// Number of days, or `forever`.
        days: String,
    },
    /// Sends logs to another server from now on.
    ForwardLogs {
        /// Begins with `https://`.
        address: String,
        /// `otlp` or `lines`.
        form: String,
        /// Name there, empty if it asks for none or for a token.
        account: String,
        /// Its password, or the token. **Secret.**
        password: String,
        /// Certificate of the other side in PEM form, empty if the system knows it.
        certificate: String,
        /// Whether it gets the audit.
        audit: bool,
        /// Whether it gets the output of Cubes.
        output: bool,
    },
    /// Does not send them any more.
    EndForwarding {},
    /// Sends one entry to see whether it is accepted.
    TestForwarding {},
    /// Turns the firewall of the server on or off. A new one is only tried until
    /// somebody confirms it.
    SetFirewall {
        /// `on` or `off`.
        state: String,
        /// Networks that reach SSH and the web interface, with commas between. Empty
        /// for everybody.
        managers: String,
        /// Further ports, for example `5432,51820/udp`.
        more: String,
    },
    /// Keeps the one that is being tried.
    KeepFirewall {},
    /// Chooses stricter settings of SSH and the kernel.
    HardenServer {
        /// Passwords for SSH: `refused` or `allowed`.
        passwords: String,
        /// The kernel: `strict` or `usual`.
        kernel: String,
    },
    /// Ends what is under way, as long as that is possible.
    CancelSoftware {},
}
