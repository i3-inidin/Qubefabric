//! The table of rights: what an action needs before it may happen.
//!
//! Signing in and looking are always possible. Every change needs a role that
//! was activated for a limited time. Actions that lose data or widen what may
//! run have a role of their own and need a fresh proof as well.
//!
//! One person may hold all roles. A second person is never required.

mod action;

use qf_types::{ErrorCode, Failure};

pub use action::{Action, Rule};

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
            Action::ShapeSite,
            Action::SetVisitor,
            Action::RemoveVisitor,
            Action::SetAddress,
            Action::ClearAddress,
            Action::SetKms,
            Action::DeleteVolume,
            Action::SetStorage,
            Action::TakeSpace,
            Action::ReturnSpace,
            Action::CreatePartition,
            Action::GrowPartition,
            Action::DeletePartition,
            Action::UsePartition,
            Action::MoveVolume,
            Action::MoveLogs,
            Action::SetFirewall,
            Action::KeepFirewall,
            Action::HardenServer,
            Action::KeepLogs,
            Action::ForwardLogs,
            Action::TestForwarding,
            Action::SetAssistant,
            Action::EndAssistant,
            Action::SetAlerts,
            Action::TestAlerts,
            Action::SetBackup,
            Action::BackUp,
            Action::CancelBackup,
            Action::Restore,
            Action::TryBackup,
            Action::ExportCube,
            Action::ImportCube,
            Action::DeleteExport,
            Action::LookForSoftware,
            Action::SetSoftwarePlan,
            Action::UpdateQubefabric,
            Action::ReturnQubefabric,
            Action::InstallPackages,
            Action::CancelSoftware,
            Action::RunCommand,
            Action::CancelCommand,
            Action::ConfineCube,
            Action::ReleaseCube,
            Action::SetCare,
            Action::SetCarePlan,
            Action::CheckImages,
            Action::InstallNewest,
            Action::NoteFindings,
            Action::InvitePasskey,
            Action::RemovePasskey,
            Action::AddAccount,
            Action::SetRoles,
            Action::ReplaceKey,
            Action::RemoveAccount,
            Action::SetExternal,
            Action::LetIn,
            Action::EndExternal,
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
