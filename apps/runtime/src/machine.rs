//! The screen and the keyboard of virtual machines, for the web interface.

use qf_runtime::{Manifest, manifest};
use qf_types::{ErrorCode, Failure, OrFail};
use serde_json::{Value, json};

use crate::cube;

/// What has changed on the screen of a machine, for somebody who has seen this much.
pub fn screen(name: &str, seen: &[u8], wait: bool) -> Result<String, Failure> {
    let what = "screen";
    let seen = std::str::from_utf8(seen).or_fail(ErrorCode::Invalid, what)?;
    let changes = qf_runtime::screen(&cube(name)?, seen, wait)?;
    serde_json::to_string(&changes).or_fail(ErrorCode::Invalid, what)
}

/// Presses keys and moves the pointer.
pub fn press(name: &str, acts: &[u8]) -> Result<String, Failure> {
    qf_runtime::press(&cube(name)?, acts)?;
    Ok(String::new())
}

/// What an overview says about a Cube if it is a machine, and about its owner if it
/// is an extension.
pub fn data(cube: &qf_runtime::Cube) -> (Value, Value) {
    let manifest = manifest(cube).and_then(|text| Manifest::parse(text.as_bytes()));
    let Ok(manifest) = manifest else {
        return (Value::Null, Value::Null);
    };
    let machine = manifest.machine.map(|machine| {
        json!({
            "processors": machine.processors,
            "memoryMib": machine.memory_mib,
            "diskGib": machine.disk_gib,
            "disc": machine.media,
            "keyboard": machine.user_data.as_deref().and_then(keyboard),
        })
    });
    (json!(machine), json!(manifest.extends))
}

/// The keyboard that the form for a new machine has chosen there.
fn keyboard(data: &str) -> Option<String> {
    let settings = data.strip_prefix("#cloud-config\n")?;
    let settings: Value = serde_json::from_str(settings).ok()?;
    Some(settings["keyboard"]["layout"].as_str()?.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keyboard_of_a_machine_is_known() {
        let german = "#cloud-config\n{\"keyboard\": {\"layout\": \"de\"}}\n";
        assert_eq!(keyboard(german).as_deref(), Some("de"));
        assert_eq!(keyboard("#cloud-config\n{}"), None);
        assert_eq!(keyboard("#!/bin/sh\n"), None);
    }
}
