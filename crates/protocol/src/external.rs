//! Orders about an identity service elsewhere that vouches for people.

use serde::{Deserialize, Serialize};

/// Which service that is, and whom it lets in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "order",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ExternalOrder {
    /// Connects the server to an identity service.
    SetExternal {
        /// Its address, as it names itself.
        issuer: String,
        /// Name of this server there.
        client: String,
        /// The secret belonging to it. Empty: the one from before, or none.
        #[serde(default)]
        secret: String,
        /// What the service is asked to tell, with spaces in between. Empty: the usual.
        #[serde(default)]
        scopes: String,
        /// The field with the groups in its answer. Empty: the usual.
        #[serde(default)]
        claim: String,
        /// Longest duration of a session.
        #[serde(default)]
        minutes: Option<u64>,
        /// Whether confirming needs the moment at which somebody has proven themselves.
        #[serde(default)]
        dated: Option<bool>,
        /// The only certificate that vouches for it, in PEM form. Empty: those of the
        /// system.
        #[serde(default)]
        authority: String,
    },
    /// Nobody gets in through it any more.
    EndExternal {},
    /// Lets all members of a group in.
    SetGroup {
        /// Its name, exactly as the service writes it.
        group: String,
        /// Names of the roles they may activate.
        roles: Vec<String>,
    },
    /// No longer lets them in.
    RemoveGroup {
        /// Its name.
        group: String,
    },
    /// Lets one person in who has tried to.
    LetIn {
        /// Their name at the service.
        subject: String,
        /// The account they get, or a present one that becomes theirs as well.
        account: String,
        /// Names of the roles of a new one.
        #[serde(default)]
        roles: Vec<String>,
    },
    /// The service no longer vouches for this account.
    Unlink {
        /// Name of the account.
        account: String,
    },
}
