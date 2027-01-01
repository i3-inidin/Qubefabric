//! The table of rights: what an action needs before it may happen.
//!
//! Signing in and looking are always possible. Every change needs a role that
//! was activated for a limited time. Actions that lose data or widen what may
//! run have a role of their own and need a fresh proof as well.
//!
//! One person may hold all roles. A second person is never required.

use qf_types::{ErrorCode, Failure};

/// A set of duties that can be activated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Start Cubes and stop them in an orderly way.
    Operation,
    /// End a Cube that does not stop in time, and lose its unsaved work.
    ForcedEnd,
    /// Run commands in a running Cube, and so see and change everything in it.
    Commands,
    /// Cut Cubes off if something is wrong with them, and take that back.
    Incidents,
    /// Decide whose signatures count for images.
    ImageTrust,
    /// Decide which Cubes may reach each other.
    Connections,
    /// Decide what Cubes may reach on the internet, and what can be reached from
    /// there.
    Internet,
    /// Connect the server to a key management service.
    Keys,
    /// Delete the data of a Cube for good, or replace it from a backup.
    DataDeletion,
    /// Decide where the logs lie.
    Logs,
    /// Decide who may sign in, and how.
    Accounts,
}

impl Role {
    /// All roles.
    pub const ALL: [Self; 11] = [
        Self::Operation,
        Self::ForcedEnd,
        Self::Commands,
        Self::Incidents,
        Self::ImageTrust,
        Self::Connections,
        Self::Internet,
        Self::Keys,
        Self::DataDeletion,
        Self::Logs,
        Self::Accounts,
    ];

    /// The name used in commands and files.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Operation => "operation",
            Self::ForcedEnd => "forced-end",
            Self::Commands => "commands",
            Self::Incidents => "incidents",
            Self::ImageTrust => "image-trust",
            Self::Connections => "connections",
            Self::Internet => "internet",
            Self::Keys => "keys",
            Self::DataDeletion => "data-deletion",
            Self::Logs => "logs",
            Self::Accounts => "accounts",
        }
    }

    /// Finds a role by its name.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|role| role.name() == name)
    }
}

/// Something a person can order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Start a Cube.
    StartCube,
    /// Delete a Cube with its volumes.
    RemoveCube,
    /// Store a secret for Cubes.
    SetSecret,
    /// Delete one.
    RemoveSecret,
    /// Fetch an image from a registry.
    FetchImage,
    /// End that.
    CancelFetch,
    /// Let a fetched image run.
    AcceptImage,
    /// Remove a fetched image.
    RemoveImage,
    /// Ask a Cube to stop.
    StopCube,
    /// End a Cube that does not stop in time.
    ForceEnd,
    /// Run a command in a running Cube.
    RunCommand,
    /// End it.
    CancelCommand,
    /// Cut a Cube off.
    ConfineCube,
    /// Take that back.
    ReleaseCube,
    /// Replace a Cube by a new version once nobody is connected to it any more.
    UpdateCube,
    /// Replace it by its former version in the same way.
    RevertCube,
    /// Restart the server once all Cubes have stopped in an orderly way.
    RestartServer,
    /// Not wait for that, cut connections off and end programs.
    ForceUpdate,
    /// Break an update off.
    CancelUpdate,
    /// Let it continue after the maintenance window.
    ContinueUpdate,
    /// Decide when updates may begin.
    SetWindow,
    /// Accept images signed with a further key.
    TrustKey,
    /// No longer accept images signed with a key.
    DistrustKey,
    /// Permit a connection between two Cubes.
    Allow,
    /// No longer permit it.
    Withdraw,
    /// Let a Cube reach something on the internet.
    AllowExit,
    /// No longer let it.
    WithdrawExit,
    /// Decide how much memory and processor the gateway to the internet may use.
    LimitGateway,
    /// Replace it by a new one, and cut everybody off.
    RestartGateway,
    /// Let the internet reach a Cube through a port of the server.
    OpenPort,
    /// Close the port.
    ClosePort,
    /// Publish a website.
    AddSite,
    /// Choose the authority for certificates.
    SetAuthority,
    /// Replace its certificate.
    SetCertificate,
    /// End it.
    RemoveSite,
    /// Let people reach the web interface from the internet.
    SetAddress,
    /// No longer let them.
    ClearAddress,
    /// Connect the server to a KMS.
    SetKms,
    /// Delete a volume with its data.
    DeleteVolume,
    /// Choose the folder in which backups and logs get their places.
    SetStorage,
    /// Move the logs to another disk.
    MoveLogs,
    /// Decide who is told when something is wrong.
    SetAlerts,
    /// Send them a test.
    TestAlerts,
    /// Decide where backups go, and when.
    SetBackup,
    /// Make one now.
    BackUp,
    /// End what is under way.
    CancelBackup,
    /// Bring a Cube back, and replace what is there.
    Restore,
    /// Add a passkey to the own account.
    InvitePasskey,
    /// Remove one from it.
    RemovePasskey,
    /// Let a further person sign in.
    AddAccount,
    /// Decide anew what they may do.
    SetRoles,
    /// Use another personal key for the own account.
    ReplaceKey,
    /// No longer let them.
    RemoveAccount,
}

/// What an action needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rule {
    /// This role must be active.
    pub role: Role,
    /// The person must prove themselves again, for exactly this order.
    pub fresh_proof: bool,
    /// The action only makes the server safer or quieter. It must stay possible
    /// even if it cannot be recorded, for example because the disk is full.
    pub protective: bool,
}

impl Action {
    /// The rule for this action.
    #[must_use]
    pub const fn rule(self) -> Rule {
        let (role, fresh_proof, protective) = match self {
            Self::StartCube
            | Self::SetSecret
            | Self::FetchImage
            | Self::RemoveImage
            | Self::UpdateCube
            | Self::RevertCube
            | Self::RestartServer
            | Self::ContinueUpdate
            | Self::SetWindow
            | Self::SetAlerts
            | Self::TestAlerts
            | Self::SetBackup
            | Self::BackUp => (Role::Operation, false, false),
            Self::StopCube | Self::CancelUpdate | Self::CancelFetch | Self::CancelBackup => {
                (Role::Operation, false, true)
            }
            // Moving the logs may depend on it, so it must be possible without them.
            Self::SetStorage => (Role::Operation, false, true),
            Self::ForceEnd | Self::ForceUpdate | Self::RestartGateway => {
                (Role::ForcedEnd, true, false)
            }
            Self::RunCommand => (Role::Commands, true, false),
            Self::CancelCommand => (Role::Commands, false, true),
            // Every second counts.
            Self::ConfineCube => (Role::Incidents, false, true),
            Self::ReleaseCube => (Role::Incidents, true, false),
            Self::LimitGateway => (Role::Internet, false, false),
            Self::TrustKey | Self::AcceptImage => (Role::ImageTrust, true, false),
            Self::DistrustKey => (Role::ImageTrust, false, true),
            Self::Allow => (Role::Connections, true, false),
            Self::Withdraw => (Role::Connections, false, true),
            Self::AllowExit
            | Self::OpenPort
            | Self::AddSite
            | Self::SetCertificate
            | Self::SetAuthority
            | Self::SetAddress => (Role::Internet, true, false),
            Self::WithdrawExit | Self::ClosePort | Self::RemoveSite | Self::ClearAddress => {
                (Role::Internet, false, true)
            }
            Self::SetKms => (Role::Keys, true, false),
            Self::DeleteVolume | Self::RemoveCube | Self::RemoveSecret | Self::Restore => {
                (Role::DataDeletion, true, false)
            }
            // Solves the very problem that nothing can be recorded.
            Self::MoveLogs => (Role::Logs, true, true),
            Self::InvitePasskey | Self::AddAccount | Self::SetRoles | Self::ReplaceKey => {
                (Role::Accounts, true, false)
            }
            Self::RemovePasskey | Self::RemoveAccount => (Role::Accounts, false, true),
        };
        Rule {
            role,
            fresh_proof,
            protective,
        }
    }

    /// The name used in the audit.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::StartCube => "start-cube",
            Self::RemoveCube => "remove-cube",
            Self::SetSecret => "set-secret",
            Self::RemoveSecret => "remove-secret",
            Self::FetchImage => "fetch-image",
            Self::CancelFetch => "cancel-fetch",
            Self::AcceptImage => "accept-image",
            Self::RemoveImage => "remove-image",
            Self::StopCube => "stop-cube",
            Self::ForceEnd => "force-end",
            Self::RunCommand => "run-command",
            Self::CancelCommand => "cancel-command",
            Self::ConfineCube => "confine-cube",
            Self::ReleaseCube => "release-cube",
            Self::UpdateCube => "update-cube",
            Self::RevertCube => "revert-cube",
            Self::RestartServer => "restart-server",
            Self::ForceUpdate => "force-update",
            Self::CancelUpdate => "cancel-update",
            Self::ContinueUpdate => "continue-update",
            Self::SetWindow => "set-window",
            Self::TrustKey => "trust-key",
            Self::DistrustKey => "distrust-key",
            Self::Allow => "allow-connection",
            Self::Withdraw => "withdraw-connection",
            Self::AllowExit => "allow-internet",
            Self::WithdrawExit => "withdraw-internet",
            Self::LimitGateway => "limit-gateway",
            Self::RestartGateway => "restart-gateway",
            Self::OpenPort => "open-port",
            Self::ClosePort => "close-port",
            Self::AddSite => "add-website",
            Self::SetAuthority => "set-authority",
            Self::SetCertificate => "set-certificate",
            Self::RemoveSite => "remove-website",
            Self::SetAddress => "set-address",
            Self::ClearAddress => "clear-address",
            Self::SetKms => "set-kms",
            Self::DeleteVolume => "delete-volume",
            Self::SetStorage => "set-storage",
            Self::MoveLogs => "move-logs",
            Self::SetAlerts => "set-alerts",
            Self::TestAlerts => "test-alerts",
            Self::SetBackup => "set-backup",
            Self::BackUp => "back-up",
            Self::CancelBackup => "cancel-backup",
            Self::Restore => "restore",
            Self::InvitePasskey => "invite-passkey",
            Self::RemovePasskey => "remove-passkey",
            Self::AddAccount => "add-account",
            Self::SetRoles => "set-roles",
            Self::ReplaceKey => "replace-key",
            Self::RemoveAccount => "remove-account",
        }
    }
}

/// Checks an action against the active roles and the fresh proof.
///
/// # Errors
///
/// `Denied` without the role, `MissingProof` without the proof.
pub fn authorize(action: Action, active: &[Role], proven: bool) -> Result<(), Failure> {
    let rule = action.rule();
    if !active.contains(&rule.role) {
        let text = format!("the role {} is not active", rule.role.name());
        return Err(Failure::new(ErrorCode::Denied, text));
    }
    if rule.fresh_proof && !proven {
        let text = "this order must be confirmed with the personal key";
        return Err(Failure::new(ErrorCode::MissingProof, text));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_action_needs_its_own_role() {
        for action in [
            Action::StartCube,
            Action::RemoveCube,
            Action::SetSecret,
            Action::RemoveSecret,
            Action::FetchImage,
            Action::CancelFetch,
            Action::AcceptImage,
            Action::RemoveImage,
            Action::StopCube,
            Action::ForceEnd,
            Action::UpdateCube,
            Action::RevertCube,
            Action::RestartServer,
            Action::ForceUpdate,
            Action::CancelUpdate,
            Action::ContinueUpdate,
            Action::SetWindow,
            Action::TrustKey,
            Action::DistrustKey,
            Action::Allow,
            Action::Withdraw,
            Action::AllowExit,
            Action::WithdrawExit,
            Action::LimitGateway,
            Action::RestartGateway,
            Action::OpenPort,
            Action::ClosePort,
            Action::AddSite,
            Action::SetAuthority,
            Action::SetCertificate,
            Action::RemoveSite,
            Action::SetAddress,
            Action::ClearAddress,
            Action::SetKms,
            Action::DeleteVolume,
            Action::SetStorage,
            Action::MoveLogs,
            Action::SetAlerts,
            Action::TestAlerts,
            Action::SetBackup,
            Action::BackUp,
            Action::CancelBackup,
            Action::Restore,
            Action::RunCommand,
            Action::CancelCommand,
            Action::ConfineCube,
            Action::ReleaseCube,
            Action::InvitePasskey,
            Action::RemovePasskey,
            Action::AddAccount,
            Action::SetRoles,
            Action::ReplaceKey,
            Action::RemoveAccount,
        ] {
            let role = action.rule().role;
            let others: Vec<Role> = Role::ALL.into_iter().filter(|&r| r != role).collect();
            assert!(authorize(action, &others, true).is_err());
            assert!(authorize(action, &[], true).is_err());
            assert!(authorize(action, &[role], true).is_ok());
        }
    }

    #[test]
    fn losing_data_and_widening_trust_need_a_fresh_proof() {
        for action in [
            Action::ForceEnd,
            Action::ForceUpdate,
            Action::RemoveCube,
            Action::Restore,
            Action::TrustKey,
            Action::Allow,
        ] {
            let failure = authorize(action, &Role::ALL, false).unwrap_err();
            assert_eq!(failure.code(), ErrorCode::MissingProof);
            assert!(!action.rule().protective);
        }
        assert!(authorize(Action::StartCube, &Role::ALL, false).is_ok());
    }

    #[test]
    fn roles_are_found_by_name() {
        for role in Role::ALL {
            assert_eq!(Role::parse(role.name()), Some(role));
        }
        assert_eq!(Role::parse("root"), None);
    }
}
