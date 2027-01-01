//! Orders about the server itself.

use qf_access::Action;
use qf_protocol::ServerOrder;
use serde_json::json;

use crate::orders::Checked;

const SOFTWARE: &str = "software of the server";
const LOGS: &str = "logs";
const ASSISTANT: &str = "assistant";
const PROTECTION: &str = "protection of the server";

impl<'a> Checked<'a> {
    /// Reads one.
    pub(crate) fn of_software(order: &'a ServerOrder) -> Self {
        match order {
            ServerOrder::LookForSoftware {} => {
                Self::plain(Action::LookForSoftware, SOFTWARE, vec!["system-look"])
            }
            ServerOrder::SetSoftwarePlan {
                qubefabric,
                packages,
            } => {
                let words = vec!["system-plan", qubefabric, packages];
                Self::plain(Action::SetSoftwarePlan, SOFTWARE, words)
            }
            ServerOrder::UpdateQubefabric { commit } => {
                let words = vec!["system-renew", commit];
                Self::plain(Action::UpdateQubefabric, SOFTWARE, words)
            }
            ServerOrder::ReturnQubefabric {} => {
                Self::plain(Action::ReturnQubefabric, SOFTWARE, vec!["system-back"])
            }
            ServerOrder::InstallPackages {} => {
                Self::plain(Action::InstallPackages, SOFTWARE, vec!["system-packages"])
            }
            ServerOrder::SetAlertRules {
                disk,
                memory,
                processor,
                cube_memory,
                after,
                again,
            } => {
                let limits = [disk, memory, processor, cube_memory, after, again];
                let words = ["alerts-rules"].into_iter();
                let words = words.chain(limits.map(String::as_str)).collect();
                Self::plain(Action::SetAlerts, "alerts", words)
            }
            ServerOrder::SetAssistant {
                address,
                name,
                key,
                authority,
                own,
            } => {
                let fields = json!({
                    "address": address,
                    "name": name,
                    "key": key,
                    "authority": authority,
                    "own": own,
                });
                let mut order = Self::plain(Action::SetAssistant, ASSISTANT, vec!["assist-set"]);
                order.input = fields.to_string().into_bytes().into();
                order
            }
            ServerOrder::EndAssistant {} => {
                Self::plain(Action::EndAssistant, ASSISTANT, vec!["assist-off"])
            }
            ServerOrder::KeepLogs { days } => {
                Self::plain(Action::KeepLogs, LOGS, vec!["log-keep", days])
            }
            ServerOrder::ForwardLogs {
                address,
                form,
                account,
                password,
                certificate,
                audit,
                output,
            } => {
                let fields = json!({
                    "address": address,
                    "form": form,
                    "account": account,
                    "password": password,
                    "certificate": certificate,
                    "audit": audit,
                    "output": output,
                });
                let mut order = Self::plain(Action::ForwardLogs, LOGS, vec!["log-forward"]);
                order.input = fields.to_string().into_bytes().into();
                order
            }
            ServerOrder::EndForwarding {} => {
                Self::plain(Action::ForwardLogs, LOGS, vec!["log-forward-off"])
            }
            ServerOrder::TestForwarding {} => {
                Self::plain(Action::TestForwarding, LOGS, vec!["log-forward-test"])
            }
            ServerOrder::SetFirewall {
                state,
                managers,
                more,
            } => {
                let words = vec!["guard-set", state, managers, more];
                Self::plain(Action::SetFirewall, PROTECTION, words)
            }
            ServerOrder::KeepFirewall {} => {
                Self::plain(Action::KeepFirewall, PROTECTION, vec!["guard-keep"])
            }
            ServerOrder::HardenServer { passwords, kernel } => {
                let words = vec!["guard-harden", passwords, kernel];
                Self::plain(Action::HardenServer, PROTECTION, words)
            }
            ServerOrder::CancelSoftware {} => {
                let words = vec!["system-cancel"];
                // It must not wait for what it ends.
                Self::plain(Action::CancelSoftware, "end of work on the software", words)
            }
        }
    }
}
