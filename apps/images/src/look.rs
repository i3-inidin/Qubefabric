//! Looks at an image that is in use already: for new weaknesses, and for newer
//! content under its name.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use qf_supply::{Contents, Reference, Weaknesses};
use qf_types::{ErrorCode, Failure, OrFail};
use qf_weakness::{collection, describe, look_up};
use serde::Deserialize;
use serde_json::json;

use crate::registry::Registry;

/// What to look at. It comes from the helper with root rights.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Look {
    /// Its packages.
    contents: Contents,
    /// Weaknesses that need not be described again.
    known: BTreeSet<String>,
    /// Name of the image, if it came from a registry.
    reference: Option<String>,
    /// Who asks the registry: name and password.
    account: Option<(String, String)>,
}

/// Writes what it finds into the file `look.json`. Each part can fail on its own.
pub fn look(order: &Look, folder: &Path) -> Result<(), Failure> {
    let weaknesses = look_up(&order.contents);
    let mut details = Ok(Vec::new());
    if let Ok(Weaknesses::Checked { found, .. }) = &weaknesses
        && let Some(system) = &order.contents.system
        && let Some(collection) = collection(system)
    {
        let new = found.iter().map(|one| one.id.clone());
        let new: BTreeSet<String> = new.filter(|id| !order.known.contains(id)).collect();
        details = describe(&new, &collection);
    }
    let newest = order.reference.as_ref().map(|reference| {
        let reference = Reference::parse(reference)?;
        Registry::new(&reference, order.account.clone(), folder).newest()
    });
    let newest = newest.transpose();
    let result = json!({
        "weaknesses": weaknesses.as_ref().ok(),
        "weaknessFailure": weaknesses.as_ref().err().map(ToString::to_string),
        "details": details.as_ref().ok(),
        "detailFailure": details.as_ref().err().map(ToString::to_string),
        "newest": newest.as_ref().ok().and_then(Option::as_ref).map(ToString::to_string),
        "newestFailure": newest.as_ref().err().map(ToString::to_string),
    });
    let written = fs::write(folder.join("look.json"), result.to_string());
    written.or_fail(ErrorCode::Unavailable, "cannot describe the image")
}
