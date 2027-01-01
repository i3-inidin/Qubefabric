//! Orders about the care for Cubes that run.

use qf_access::Action;
use qf_protocol::CareOrder;
use qf_types::Failure;
use serde_json::json;

use crate::orders::{Checked, name};

impl<'a> Checked<'a> {
    /// Reads one.
    pub(crate) fn of_care(order: &'a CareOrder) -> Result<Self, Failure> {
        // Another target than the Cube itself: it must stay possible to stop it.
        let about = |cube: &str| format!("care for cube {cube}");
        match order {
            CareOrder::SetCare {
                cube,
                versions,
                severity,
                weakness,
                behavior,
                attack,
                account,
                secret,
            } => {
                let words = vec!["care-set", name(cube)?];
                let mut order = Self::plain(Action::SetCare, &about(cube), words);
                let fields = json!({
                    "versions": versions,
                    "severity": severity,
                    "weakness": weakness,
                    "behavior": behavior,
                    "attack": attack,
                    "account": account,
                    "secret": secret,
                });
                order.input = fields.to_string().into_bytes().into();
                Ok(order)
            }
            CareOrder::SetCarePlan { time } => {
                let words = vec!["care-plan", time];
                Ok(Self::plain(Action::SetCarePlan, "images", words))
            }
            CareOrder::CheckImages {} => {
                let words = vec!["care-now"];
                Ok(Self::plain(Action::CheckImages, "images", words))
            }
            CareOrder::InstallNewest { cube } => {
                let words = vec!["care-install", name(cube)?];
                Ok(Self::plain(Action::InstallNewest, &about(cube), words))
            }
            CareOrder::NoteFindings { cube } => {
                let words = vec!["care-known", name(cube)?];
                Ok(Self::plain(Action::NoteFindings, &about(cube), words))
            }
        }
    }
}
