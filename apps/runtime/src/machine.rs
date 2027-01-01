//! The screen and the keyboard of virtual machines, for the web interface.

use qf_crypto::bytes;
use qf_runtime::{Manifest, manifest};
use qf_types::Failure;
use serde_json::{Value, json};

use crate::cube;

/// What is on the screen of a machine: a PNG in Base64.
pub fn screen(name: &str) -> Result<String, Failure> {
    Ok(bytes::text(&qf_runtime::screen(&cube(name)?)?))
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
        })
    });
    (json!(machine), json!(manifest.extends))
}
