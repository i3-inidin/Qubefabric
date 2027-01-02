//! Everything that changes a server, and what a person sees before that.

use qf_crypto::{digest, join};
use qf_types::Digest;
use serde::{Deserialize, Serialize};

use crate::{CareOrder, CopyOrder, ExternalOrder, ServerOrder, SiteOrder, SpaceOrder};

/// Something that changes the server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "order",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Order {
    /// Starts a Cube.
    StartCube {
        /// Name of the Cube.
        cube: String,
        /// Its manifest, as written.
        manifest: String,
        /// Absolute path of the image folder on the server.
        images: String,
    },
    /// Deletes a Cube that does not run, with its volumes and permissions.
    RemoveCube {
        /// Name of the Cube.
        cube: String,
    },
    /// Stores a secret that Cubes can get.
    SetSecret {
        /// Its name.
        name: String,
        /// Its content. **Secret.**
        value: String,
    },
    /// Deletes a secret that no Cube uses.
    RemoveSecret {
        /// Its name.
        name: String,
    },
    /// Fetches an image from a registry and examines it.
    FetchImage {
        /// Its name, for example `docker.io/library/nginx:1.29`.
        name: String,
        /// Account at the registry. Empty if the image is public.
        account: String,
        /// Name of the secret with its password.
        secret: String,
        /// Do not ask for known weaknesses.
        offline: bool,
    },
    /// Ends the fetch that is under way.
    CancelFetch,
    /// Lets a fetched image run here.
    AcceptImage {
        /// Its digest.
        image: String,
    },
    /// Removes a fetched image.
    RemoveImage {
        /// Its digest.
        image: String,
    },
    /// Asks a Cube to stop.
    StopCube {
        /// Name of the Cube.
        cube: String,
    },
    /// Ends a Cube at once. Unsaved work is lost.
    ForceEnd {
        /// Name of the Cube.
        cube: String,
    },
    /// Runs a command in a running Cube and keeps what it says.
    RunCommand {
        /// Name of the Cube.
        cube: String,
        /// Program and arguments.
        command: Vec<String>,
        /// How many seconds it may take.
        seconds: String,
    },
    /// Cuts a Cube off, because something is wrong with it.
    ConfineCube {
        /// Name of the Cube.
        cube: String,
        /// `limit`, `separate` or `isolate`.
        measure: String,
        /// Why.
        reason: String,
    },
    /// Takes that back.
    ReleaseCube {
        /// Name of the Cube.
        cube: String,
    },
    /// Ends the command that is running there.
    CancelCommand {
        /// Name of the Cube.
        cube: String,
    },
    /// Replaces a running Cube by a new version, once nobody is connected to it.
    UpdateCube {
        /// Name of the Cube.
        cube: String,
        /// Its new manifest, as written.
        manifest: String,
        /// Absolute path of the image folder on the server.
        images: String,
    },
    /// Replaces it by its former version in the same way.
    RevertCube {
        /// Name of the Cube.
        cube: String,
    },
    /// Stops all Cubes in an orderly way and restarts the server.
    RestartServer,
    /// Does not wait any longer, but cuts off exactly what the preview named.
    ForceUpdate {
        /// Name of the Cube, or nothing for the restart of the server.
        cube: Option<String>,
    },
    /// Breaks an update off and lets everybody in again.
    CancelUpdate {
        /// The same.
        cube: Option<String>,
    },
    /// Lets an update continue after the end of the maintenance window.
    ContinueUpdate {
        /// The same.
        cube: Option<String>,
    },
    /// Updates only begin at this time of day.
    SetWindow {
        /// For example `22:00-04:00`, by the clock of the server.
        times: String,
        /// Whether a person decides at its end about updates that still wait.
        ask: bool,
    },
    /// Updates may begin at any time.
    ClearWindow,
    /// Accepts images signed with this key.
    TrustKey {
        /// The public key in PEM form.
        key: String,
    },
    /// No longer accepts images signed with this key.
    DistrustKey {
        /// Short name of the key.
        key: String,
    },
    /// Lets one Cube open connections to another one.
    Allow {
        /// The Cube that opens the connection.
        from: String,
        /// The Cube that is reached.
        to: String,
        /// The TCP port at which it listens.
        port: String,
    },
    /// No longer permits that and cuts off open connections.
    Withdraw {
        /// The Cube that opens the connection.
        from: String,
        /// The Cube that is reached.
        to: String,
        /// The TCP port at which it listens.
        port: String,
    },
    /// Lets a Cube open connections to a target on the internet.
    AllowInternet {
        /// The Cube.
        cube: String,
        /// The target: `*`, a name, a range of addresses, each with `:port`.
        to: String,
    },
    /// No longer permits that and cuts off open connections.
    WithdrawInternet {
        /// The Cube.
        cube: String,
        /// The target.
        to: String,
    },
    /// Leads everybody who connects to a port of the server to a Cube.
    OpenPort {
        /// The TCP port of the server.
        port: String,
        /// The Cube.
        cube: String,
        /// The TCP port at which it listens.
        at: String,
        /// Whether it learns the address of each visitor with the PROXY protocol.
        proxy_protocol: bool,
    },
    /// Closes a port and cuts off its visitors.
    ClosePort {
        /// The TCP port of the server.
        port: String,
    },
    /// Publishes a website.
    AddSite {
        /// Its full name.
        name: String,
        /// The Cube with the pages.
        cube: String,
        /// The TCP port at which it listens.
        port: String,
        /// Certificate for the name and those that vouch for it, in PEM form. If it
        /// is empty like its key, the server fetches one and renews it.
        certificate: String,
        /// Its private key in PEM form. **Secret.**
        key: String,
    },
    /// Replaces the certificate of a website.
    SetCertificate {
        /// Name of the website.
        name: String,
        /// The new certificate, in PEM form. If it is empty like its key, the server
        /// fetches one and renews it.
        certificate: String,
        /// Its private key in PEM form. **Secret.**
        key: String,
    },
    /// Ends a website.
    RemoveSite {
        /// Its name.
        name: String,
    },
    /// Chooses the authority that the server asks for certificates.
    SetAuthority {
        /// Address of its table of contents, or `default`.
        address: String,
        /// Its own certificate in PEM form, empty if the system knows it.
        certificate: String,
    },
    /// Lets people reach the web interface from the internet under this name.
    SetAddress {
        /// Full name that leads to this server.
        name: String,
        /// Certificate for it and those that vouch for it, in PEM form. If it is
        /// empty like its key, the server fetches one and renews it.
        certificate: String,
        /// Its private key in PEM form. **Secret.**
        key: String,
    },
    /// Only lets programs on the server reach it.
    ClearAddress,
    /// Connects the server to a key management service.
    SetKms {
        /// `openbao` if empty, `aws`, `azure`, `google` or `ovh`.
        #[serde(default)]
        provider: String,
        /// Its address, empty if the provider has only one.
        address: String,
        /// Certificates that vouch for it, in PEM form.
        authority: String,
        /// Name of the key there.
        key: String,
        /// Its namespace, region, tenant or domain.
        #[serde(default)]
        realm: String,
        /// Who the server is there.
        #[serde(default)]
        account: String,
        /// The proof for that, empty to keep the one from before. **Secret.**
        #[serde(default)]
        secret: String,
    },
    /// Deletes a volume with its data.
    DeleteVolume {
        /// The Cube it belongs to.
        cube: String,
        /// Its name.
        volume: String,
    },
    /// Changes what the gateway to the internet may use.
    LimitGateway {
        /// Memory in MiB.
        memory: String,
        /// Processor time in percent of one core, or `none` for no limit.
        processor: String,
    },
    /// Replaces it by a new one. All its connections are cut off.
    RestartGateway,
    /// Chooses the folder in which backups and logs get their places.
    SetStorage {
        /// Full path. What is missing is created.
        folder: String,
    },
    /// Moves the logs to another place, for example on another disk.
    MoveLogs {
        /// Name of a folder for them in the one for backups and logs.
        to: String,
    },
    /// Decides who is told when something is wrong.
    SetAlerts {
        /// Name of this receiver. Empty for the first one.
        name: String,
        /// `https://` for a web address, `smtps://` or `smtp://` for a mail server.
        /// Empty if only the topics change.
        address: String,
        /// Address of the sender. For a web address it is empty like the next three.
        from: String,
        /// Addresses of those who get it, with commas between them.
        to: String,
        /// Name at the mail server, empty if it does not ask for one.
        account: String,
        /// Its password. **Secret.**
        password: String,
        /// Certificate of the other side in PEM form, empty if the system knows it.
        certificate: String,
        /// What it wants to know, with commas between. Empty for everything.
        topics: String,
    },
    /// Does not tell this receiver any more.
    ClearAlerts {
        /// Its name. Empty if there is only one.
        name: String,
    },
    /// Sends a message to see whether it arrives.
    TestAlerts {
        /// Name of the receiver. Empty if there is only one.
        name: String,
    },
    /// Makes a backup every day from now on.
    SetBackup {
        /// Name of a folder for them in the one for backups and logs.
        folder: String,
        /// Times of day, for example `02:30` or `02:30,14:30`.
        time: String,
        /// How many of the latest are kept.
        kept: String,
        /// Of how many weeks the last one is kept as well.
        weeks: String,
        /// The same for months.
        months: String,
    },
    /// Makes no more backups.
    ClearBackup,
    /// Makes one now.
    BackUp,
    /// Ends the backup or return that is under way.
    CancelBackup,
    /// Brings a Cube back from a backup.
    Restore {
        /// Name of the backup.
        backup: String,
        /// Name of the Cube, or nothing for everything that is missing here.
        cube: Option<String>,
    },
    /// Lets the own account add a passkey in a browser.
    InvitePasskey {
        /// Name for it.
        name: String,
    },
    /// Removes a passkey from the own account.
    RemovePasskey {
        /// Its name.
        name: String,
    },
    /// Lets a further person sign in.
    AddAccount {
        /// Name of the account.
        account: String,
        /// Public part of their personal key, in PEM form.
        key: String,
        /// Names of the roles they may activate.
        roles: Vec<String>,
    },
    /// Decides anew which roles an account holds.
    SetRoles {
        /// Name of the account.
        account: String,
        /// Names of all roles that it may activate from now on.
        roles: Vec<String>,
    },
    /// Uses another personal key for the own account from now on.
    ReplaceKey {
        /// Its public part, in PEM form.
        key: String,
    },
    /// Removes an account. Its sessions end at once.
    RemoveAccount {
        /// Name of the account.
        account: String,
    },
    /// Cares for Cubes that run.
    #[serde(untagged)]
    Care(CareOrder),
    /// Takes care of copies of Cubes.
    #[serde(untagged)]
    Copies(CopyOrder),
    /// Changes the server itself.
    #[serde(untagged)]
    Server(ServerOrder),
    /// See [`SiteOrder`].
    #[serde(untagged)]
    Site(SiteOrder),
    /// See [`ExternalOrder`].
    #[serde(untagged)]
    External(ExternalOrder),
    /// See [`SpaceOrder`].
    #[serde(untagged)]
    Space(SpaceOrder),
}

/// What an order would do, in words for the person who decides.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Preview {
    /// Name of this preview. It can be used for one order only.
    pub name: String,
    /// The effects.
    pub text: String,
    /// The state of the server this is based on. It changes with everything the
    /// order depends on, even if the effects read the same afterwards.
    pub base: String,
    /// The role that is needed but not active.
    pub missing_role: Option<String>,
    /// Whether the person must confirm with their personal key.
    pub needs_proof: bool,
}

impl Preview {
    /// Checksum of what was shown together with the order it belongs to. Both
    /// sides calculate it, so a person confirms exactly what they have seen.
    #[must_use]
    pub fn digest(&self, order: &Order) -> Digest {
        let order = serde_json::to_vec(order).unwrap_or_default();
        let fields = [
            self.name.as_bytes(),
            &order,
            self.text.as_bytes(),
            self.base.as_bytes(),
        ];
        digest(&join(&fields))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Command;

    #[test]
    fn an_order_survives_the_trip_and_unknown_fields_do_not() {
        let command = Command::Preview {
            order: Order::StopCube {
                cube: "web".to_owned(),
            },
        };
        let text = serde_json::to_string(&command).unwrap();
        assert_eq!(serde_json::from_str::<Command>(&text).unwrap(), command);
        let extended = text.replace("\"web\"", "\"web\",\"force\":true");
        assert!(serde_json::from_str::<Command>(&extended).is_err());
    }

    #[test]
    fn orders_of_other_kinds_look_the_same() {
        let order = Order::Care(CareOrder::InstallNewest {
            cube: "web".to_owned(),
        });
        let text = serde_json::to_string(&order).unwrap();
        assert_eq!(text, r#"{"order":"installNewest","cube":"web"}"#);
        assert_eq!(serde_json::from_str::<Order>(&text).unwrap(), order);
        assert!(serde_json::from_str::<Order>(r#"{"order":"unknown"}"#).is_err());
    }

    #[test]
    fn the_digest_covers_name_order_and_text() {
        let order = |cube: &str| Order::StopCube {
            cube: cube.to_owned(),
        };
        let preview = Preview {
            name: "n".to_owned(),
            text: "t".to_owned(),
            base: "b".to_owned(),
            missing_role: None,
            needs_proof: false,
        };
        let mut other = preview.clone();
        other.text.push('!');
        assert_ne!(preview.digest(&order("a")), preview.digest(&order("b")));
        assert_ne!(preview.digest(&order("a")), other.digest(&order("a")));
        let mut other = preview.clone();
        other.base.push('!');
        assert_ne!(preview.digest(&order("a")), other.digest(&order("a")));
    }
}
