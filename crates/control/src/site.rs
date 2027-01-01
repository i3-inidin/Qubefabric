//! Orders about how websites treat their visitors.

use qf_access::Action;
use qf_capability::{Site, Wanted};
use qf_protocol::SiteOrder;
use qf_types::{ErrorCode, Failure, OrFail};
use serde_json::json;

use crate::orders::Checked;

impl<'a> Checked<'a> {
    /// Reads one.
    pub(crate) fn of_site(order: &'a SiteOrder) -> Result<Self, Failure> {
        let (action, name, words, input) = match order {
            SiteOrder::ShapeSite {
                name,
                to,
                paths,
                from,
                login,
                upload,
                answer,
                silence,
                onward,
                strict,
            } => {
                let wanted = Wanted {
                    to: to.clone(),
                    paths: paths.clone(),
                    from: from.clone(),
                    login: login.clone(),
                    upload: upload.clone(),
                    answer: answer.clone(),
                    silence: silence.clone(),
                    onward: onward.clone(),
                    strict: strict.clone(),
                };
                let input = serde_json::to_vec(&wanted).or_fail(ErrorCode::Invalid, "website")?;
                (Action::ShapeSite, name, vec!["site-shape", name], input)
            }
            SiteOrder::SetVisitor {
                name,
                account,
                password,
            } => {
                let input = json!({ "account": account, "password": password }).to_string();
                let words = vec!["site-visitor", name];
                (Action::SetVisitor, name, words, input.into_bytes())
            }
            SiteOrder::RemoveVisitor { name, account } => {
                let words = vec!["site-visitor-remove", name, account];
                (Action::RemoveVisitor, name, words, Vec::new())
            }
        };
        let target = format!("website {}", Site::name(name)?);
        let mut order = Self::plain(action, &target, words);
        order.input = input.into();
        Ok(order)
    }
}
