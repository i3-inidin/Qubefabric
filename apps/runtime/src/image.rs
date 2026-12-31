//! What an image folder on this server contains, as data for a form.

use std::path::Path;

use qf_supply::Image;
use qf_types::{ErrorCode, Failure};
use serde_json::json;

use crate::keys::trust;

/// Looks into a folder. Only what is signed with an accepted key is described:
/// an image nobody has accepted cannot be started anyway.
pub fn describe(folder: &str) -> Result<String, Failure> {
    let folder = Path::new(folder);
    if !folder.is_absolute() {
        let text = "please give the full path of the folder";
        return Err(Failure::new(ErrorCode::Invalid, text));
    }
    let approval = Image::digest_in(folder).and_then(|digest| trust()?.approve(folder, &digest))?;
    let image = Image::open(folder, &approval)?;
    let defaults = image.defaults();
    Ok(json!({
        "image": approval.digest().to_string(),
        "signer": approval.signer().to_string(),
        "about": approval.acceptance().to_string(),
        "command": defaults.command,
        "user": defaults.user,
        "folders": defaults.folders,
        "ports": defaults.ports,
    })
    .to_string())
}
