//! What people can order, and what each of it needs.

use crate::Role;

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
    /// Decide how to care for a Cube that runs.
    SetCare,
    /// Decide when images are checked.
    SetCarePlan,
    /// Check them now.
    CheckImages,
    /// Install the newer version of an image.
    InstallNewest,
    /// Know about what was found.
    NoteFindings,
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
    /// Change where its pages come from and how it treats its visitors.
    ShapeSite,
    /// Let a visitor in who knows a password.
    SetVisitor,
    /// No longer let this one in.
    RemoveVisitor,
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
    /// Give Qubefabric a part of a disk.
    TakeSpace,
    /// Take it away again.
    ReturnSpace,
    /// Create a partition.
    CreatePartition,
    /// Enlarge, mirror or repair one.
    GrowPartition,
    /// Delete one with its content.
    DeletePartition,
    /// Decide what one is used for.
    UsePartition,
    /// Take the data of a volume to another one.
    MoveVolume,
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
    /// Start one from a backup next to it, to see whether it works.
    TryBackup,
    /// Write one into a folder, readable with a passphrase.
    ExportCube,
    /// Take one over from such a folder.
    ImportCube,
    /// Delete such a folder.
    DeleteExport,
    /// Look for newer versions of Qubefabric and the system.
    LookForSoftware,
    /// Decide what happens with them every day.
    SetSoftwarePlan,
    /// Build and use a newer version of Qubefabric.
    UpdateQubefabric,
    /// Return to the version before.
    ReturnQubefabric,
    /// Install newer packages of the system.
    InstallPackages,
    /// Turn the firewall of the server on or off.
    SetFirewall,
    /// Keep the one that is being tried.
    KeepFirewall,
    /// Choose stricter settings of SSH and the kernel.
    HardenServer,
    /// Decide how long the audit is kept.
    KeepLogs,
    /// Send logs to another server, or end that.
    ForwardLogs,
    /// Send one entry there.
    TestForwarding,
    /// Let people ask a language model about this server.
    SetAssistant,
    /// End that.
    EndAssistant,
    /// End work on the software as long as possible.
    CancelSoftware,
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
    /// Decide which identity service vouches for people, and for whom.
    SetExternal,
    /// Let somebody in for whom it vouches.
    LetIn,
    /// No longer let them in this way.
    EndExternal,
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
            | Self::CheckImages
            | Self::SetBackup
            | Self::TryBackup
            | Self::LookForSoftware
            | Self::SetSoftwarePlan
            | Self::InstallPackages
            | Self::KeepFirewall
            | Self::CreatePartition
            | Self::MoveVolume
            | Self::BackUp => (Role::Operation, false, false),
            // What it brings decides about everything else.
            Self::UpdateQubefabric
            | Self::ReturnQubefabric
            | Self::SetFirewall
            | Self::HardenServer => (Role::Operation, true, false),
            Self::StopCube
            | Self::CancelUpdate
            | Self::CancelFetch
            | Self::CancelSoftware
            | Self::CancelBackup => (Role::Operation, false, true),
            // Moving the logs may depend on it, so it must be possible without them.
            Self::SetStorage | Self::GrowPartition | Self::UsePartition => {
                (Role::Operation, false, true)
            }
            Self::ForceEnd | Self::ForceUpdate | Self::RestartGateway => {
                (Role::ForcedEnd, true, false)
            }
            Self::RunCommand => (Role::Commands, true, false),
            Self::CancelCommand => (Role::Commands, false, true),
            // Every second counts.
            Self::ConfineCube => (Role::Incidents, false, true),
            Self::ReleaseCube => (Role::Incidents, true, false),
            Self::LimitGateway => (Role::Internet, false, false),
            Self::NoteFindings => (Role::Incidents, false, false),
            // With these, images are accepted that nobody has seen.
            Self::SetCare | Self::SetCarePlan | Self::InstallNewest => {
                (Role::ImageTrust, true, false)
            }
            // An import brings its image along, and the trust in whoever signed it.
            Self::TrustKey | Self::AcceptImage | Self::ImportCube => {
                (Role::ImageTrust, true, false)
            }
            Self::DistrustKey => (Role::ImageTrust, false, true),
            Self::Allow => (Role::Connections, true, false),
            Self::Withdraw => (Role::Connections, false, true),
            Self::AllowExit
            | Self::OpenPort
            | Self::AddSite
            | Self::ShapeSite
            | Self::SetVisitor
            | Self::SetCertificate
            | Self::SetAuthority
            | Self::SetAddress => (Role::Internet, true, false),
            Self::WithdrawExit
            | Self::ClosePort
            | Self::RemoveSite
            | Self::RemoveVisitor
            | Self::ClearAddress => (Role::Internet, false, true),
            // From then on, the KMS does not protect the exported data any more.
            Self::SetKms | Self::ExportCube => (Role::Keys, true, false),
            Self::DeleteVolume
            | Self::TakeSpace
            | Self::ReturnSpace
            | Self::DeletePartition
            | Self::RemoveCube
            | Self::RemoveSecret
            | Self::DeleteExport
            | Self::Restore => (Role::DataDeletion, true, false),
            // Solves the very problem that nothing can be recorded.
            Self::MoveLogs => (Role::Logs, true, true),
            Self::KeepLogs | Self::ForwardLogs | Self::SetAssistant => (Role::Logs, true, false),
            Self::EndAssistant => (Role::Logs, false, true),
            Self::TestForwarding => (Role::Logs, false, false),
            Self::InvitePasskey
            | Self::AddAccount
            | Self::SetRoles
            | Self::ReplaceKey
            | Self::SetExternal
            | Self::LetIn => (Role::Accounts, true, false),
            Self::RemovePasskey | Self::RemoveAccount | Self::EndExternal => {
                (Role::Accounts, false, true)
            }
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
            Self::SetCare => "set-care",
            Self::SetCarePlan => "set-check",
            Self::CheckImages => "check-images",
            Self::InstallNewest => "install-newest",
            Self::NoteFindings => "note-findings",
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
            Self::ShapeSite => "change-website",
            Self::SetVisitor => "set-visitor",
            Self::RemoveVisitor => "remove-visitor",
            Self::SetAddress => "set-address",
            Self::ClearAddress => "clear-address",
            Self::SetKms => "set-kms",
            Self::DeleteVolume => "delete-volume",
            Self::SetStorage => "set-storage",
            Self::TakeSpace => "take-space",
            Self::ReturnSpace => "return-space",
            Self::CreatePartition => "create-partition",
            Self::GrowPartition => "change-partition",
            Self::DeletePartition => "delete-partition",
            Self::UsePartition => "use-partition",
            Self::MoveVolume => "move-volume",
            Self::MoveLogs => "move-logs",
            Self::SetFirewall => "set-firewall",
            Self::KeepFirewall => "keep-firewall",
            Self::HardenServer => "harden-server",
            Self::KeepLogs => "keep-logs",
            Self::ForwardLogs => "forward-logs",
            Self::TestForwarding => "test-forwarding",
            Self::SetAssistant => "set-assistant",
            Self::EndAssistant => "end-assistant",
            Self::SetAlerts => "set-alerts",
            Self::TestAlerts => "test-alerts",
            Self::SetBackup => "set-backup",
            Self::BackUp => "back-up",
            Self::CancelBackup => "cancel-backup",
            Self::Restore => "restore",
            Self::TryBackup => "try-backup",
            Self::ExportCube => "export-cube",
            Self::ImportCube => "import-cube",
            Self::DeleteExport => "delete-export",
            Self::LookForSoftware => "look-for-software",
            Self::SetSoftwarePlan => "set-software-plan",
            Self::UpdateQubefabric => "update-qubefabric",
            Self::ReturnQubefabric => "return-qubefabric",
            Self::InstallPackages => "install-packages",
            Self::CancelSoftware => "cancel-software",
            Self::InvitePasskey => "invite-passkey",
            Self::RemovePasskey => "remove-passkey",
            Self::AddAccount => "add-account",
            Self::SetRoles => "set-roles",
            Self::ReplaceKey => "replace-key",
            Self::RemoveAccount => "remove-account",
            Self::SetExternal => "set-external",
            Self::LetIn => "let-in",
            Self::EndExternal => "end-external",
        }
    }
}
