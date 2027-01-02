//! Further orders: commands in Cubes, accounts, logs and backups.

use qf_access::{Action, Role};
use qf_protocol::Order;
use qf_types::{ErrorCode, Failure};
use serde_json::json;

use crate::orders::{Checked, name};

impl<'a> Checked<'a> {
    /// Reads the order of the account `me`.
    pub(crate) fn of_server(order: &'a Order, me: &'a str) -> Result<Self, Failure> {
        match order {
            Order::Care(order) => Self::of_care(order),
            Order::Copies(order) => Self::of_copies(order),
            Order::Server(order) => Ok(Self::of_software(order)),
            Order::Site(order) => Self::of_site(order),
            Order::External(order) => Self::of_external(order),
            Order::Space(order) => Self::of_space(order),
            Order::RunCommand {
                cube,
                command,
                seconds,
            } => {
                let words = vec!["command-run", name(cube)?, me, seconds];
                // Another target than the Cube itself: it must stay possible to stop it.
                let target = format!("command in cube {cube}");
                let mut order = Self::plain(Action::RunCommand, &target, words);
                order.input = json!(command).to_string().into_bytes().into();
                Ok(order)
            }
            Order::ConfineCube {
                cube,
                measure,
                reason,
            } => {
                let words = vec!["cube-confine", name(cube)?, me, measure];
                let target = format!("incident of cube {cube}");
                let mut order = Self::plain(Action::ConfineCube, &target, words);
                order.input = reason.clone().into_bytes().into();
                Ok(order)
            }
            Order::ReleaseCube { cube } => {
                let words = vec!["cube-release", name(cube)?];
                let target = format!("incident of cube {cube}");
                Ok(Self::plain(Action::ReleaseCube, &target, words))
            }
            Order::CancelCommand { cube } => {
                let words = vec!["command-cancel", name(cube)?];
                let target = format!("end of the command in cube {cube}");
                Ok(Self::plain(Action::CancelCommand, &target, words))
            }
            Order::InvitePasskey { name: passkey } => {
                let words = vec!["passkey-invite", me, name(passkey)?];
                Ok(Self::account(Action::InvitePasskey, me, words, Vec::new()))
            }
            Order::RemovePasskey { name: passkey } => {
                let words = vec!["passkey-remove", me, name(passkey)?];
                Ok(Self::account(Action::RemovePasskey, me, words, Vec::new()))
            }
            Order::ReplaceKey { key } => {
                let words = vec!["account-key", me];
                let input = key.as_bytes().to_vec();
                Ok(Self::account(Action::ReplaceKey, me, words, input))
            }
            Order::AddAccount {
                account,
                key,
                roles,
            } => {
                known(roles)?;
                let fields = json!({ "key": key, "roles": roles }).to_string();
                let words = vec!["account-add", name(account)?];
                let input = fields.into_bytes();
                Ok(Self::account(Action::AddAccount, account, words, input))
            }
            Order::SetRoles { account, roles } => {
                known(roles)?;
                let words = vec!["account-roles", name(account)?];
                let input = json!(roles).to_string().into_bytes();
                Ok(Self::account(Action::SetRoles, account, words, input))
            }
            Order::RemoveAccount { account } => {
                let words = vec!["account-remove", name(account)?];
                let none = Vec::new();
                Ok(Self::account(Action::RemoveAccount, account, words, none))
            }
            Order::LimitGateway { memory, processor } => {
                let words = vec!["gateway-limit", memory, processor];
                Ok(Self::plain(Action::LimitGateway, "gateway", words))
            }
            Order::RestartGateway => {
                let words = vec!["gateway-restart"];
                Ok(Self::plain(Action::RestartGateway, "gateway", words))
            }
            Order::SetStorage { folder } => {
                let words = vec!["storage-set", folder];
                Ok(Self::plain(Action::SetStorage, "storage", words))
            }
            Order::MoveLogs { to } => {
                let words = vec!["log-move", to];
                Ok(Self::plain(Action::MoveLogs, "logs", words))
            }
            Order::SetAuthority {
                address,
                certificate,
            } => {
                let words = vec!["site-authority", address];
                let mut order = Self::plain(Action::SetAuthority, "certificates", words);
                order.input = certificate.as_bytes().into();
                Ok(order)
            }
            Order::SetAddress {
                name,
                certificate,
                key,
            } => {
                let words = vec!["address-set", name];
                let mut order = Self::plain(Action::SetAddress, "web interface", words);
                let fields = json!({ "certificate": certificate, "key": key });
                order.input = fields.to_string().into_bytes().into();
                Ok(order)
            }
            Order::ClearAddress => {
                let words = vec!["address-clear"];
                Ok(Self::plain(Action::ClearAddress, "web interface", words))
            }
            Order::SetAlerts {
                name,
                address,
                from,
                to,
                account,
                password,
                certificate,
                topics,
            } => {
                let fields = json!({
                    "address": address,
                    "from": from,
                    "to": to,
                    "account": account,
                    "password": password,
                    "certificate": certificate,
                    "topics": topics,
                });
                let words = vec!["alerts-set", name];
                let mut order = Self::plain(Action::SetAlerts, "alerts", words);
                order.input = fields.to_string().into_bytes().into();
                Ok(order)
            }
            Order::ClearAlerts { name } => {
                let words = vec!["alerts-off", name];
                Ok(Self::plain(Action::SetAlerts, "alerts", words))
            }
            Order::TestAlerts { name } => {
                let words = vec!["alerts-test", name];
                Ok(Self::plain(Action::TestAlerts, "alerts", words))
            }
            Order::SetBackup {
                folder,
                time,
                kept,
                weeks,
                months,
            } => {
                let words = vec!["backup-set", folder, time, kept, weeks, months];
                Ok(Self::plain(Action::SetBackup, "backup", words))
            }
            Order::ClearBackup => {
                let words = vec!["backup-off"];
                Ok(Self::plain(Action::SetBackup, "backup", words))
            }
            Order::BackUp => {
                let words = vec!["backup-now"];
                Ok(Self::plain(Action::BackUp, "backup", words))
            }
            Order::CancelBackup => {
                let words = vec!["backup-cancel"];
                Ok(Self::plain(Action::CancelBackup, "backup", words))
            }
            Order::Restore { backup, cube } => {
                let mut words = vec!["restore", backup];
                let target = match cube {
                    Some(cube) => {
                        words.push(name(cube)?);
                        format!("cube {cube}")
                    }
                    None => "server".to_owned(),
                };
                Ok(Self::plain(Action::Restore, &target, words))
            }
            _ => Err(Failure::not_available_yet("this order")),
        }
    }

    fn account(action: Action, name: &str, words: Vec<&'a str>, input: Vec<u8>) -> Self {
        Self {
            action,
            target: format!("account {name}"),
            words,
            input: input.into(),
        }
    }
}

pub(crate) fn known(roles: &[String]) -> Result<(), Failure> {
    let Some(role) = roles.iter().find(|role| Role::parse(role).is_none()) else {
        return Ok(());
    };
    let text = format!("there is no role {role:?}");
    Err(Failure::new(ErrorCode::Invalid, text))
}
