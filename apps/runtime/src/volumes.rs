//! The volumes of this server, as an administrator sees them.

use qf_runtime::{Cube, State, status};
use qf_types::{ErrorCode, Failure, Id, OrFail};
use qf_volume::{Volume, delete};

/// Finds a volume by its names.
pub fn find(cube: &str, name: &str) -> Result<Volume, Failure> {
    let id = |text| Id::parse(text).or_fail(ErrorCode::Invalid, "invalid name");
    Volume::find(&id(cube)?, &id(name)?)?.ok_or_else(|| {
        let text = format!("cube {cube} has no volume {name}");
        Failure::new(ErrorCode::Invalid, text)
    })
}

/// Lists all volumes.
pub fn list() -> Result<String, Failure> {
    let volumes = Volume::all()?;
    if volumes.is_empty() {
        return Ok("there are no volumes".to_owned());
    }
    let lines = volumes.iter().map(|volume| {
        let state = if volume.is_open() { "in use" } else { "closed" };
        let key = volume.key();
        format!(
            "{:<12} {:<12} {:>7} MiB  {state}  {}key {} in {}",
            volume.cube.as_str(),
            volume.name.as_str(),
            volume.size_mib(),
            volume
                .place()
                .map_or_else(String::new, |name| format!("on partition {name}  ")),
            key.kms.key,
            key.kms.address
        )
    });
    Ok(lines.collect::<Vec<_>>().join("\n"))
}

/// Changes when the volume was deleted and created again.
pub fn revision(cube: &str, name: &str) -> Result<String, Failure> {
    let volume = find(cube, name)?;
    Ok(format!(
        "{} {} {:?}",
        volume.id(),
        volume.is_open(),
        volume.place()
    ))
}

/// Says what deleting means.
pub fn preview_delete(cube: &str, name: &str) -> Result<String, Failure> {
    let volume = find(cube, name)?;
    unused(&volume)?;
    Ok(format!(
        "Delete    volume {name} of cube {cube}, {} MiB\n\
         Effect    all its data is lost for good. Nobody can bring it back",
        volume.size_mib()
    ))
}

/// Deletes a volume with its data.
pub fn remove(cube: &str, name: &str) -> Result<String, Failure> {
    let volume = find(cube, name)?;
    unused(&volume)?;
    delete(&volume)?;
    Ok(format!("volume {name} of cube {cube} was deleted"))
}

/// A Cube that is only waiting to be started again needs its data as well.
pub fn unused(volume: &Volume) -> Result<(), Failure> {
    let cube = Cube::new(volume.cube.clone());
    let idle = match status(&cube) {
        Ok(report) => matches!(report.state, State::Ended(_)) && !cube.is_wanted(),
        // Its first start has not come far enough to be remembered.
        Err(failure) => failure.code() == ErrorCode::Invalid,
    };
    if idle && !volume.is_open() {
        return Ok(());
    }
    let text = format!(
        "cube {0} needs it, stop it first: qf cube stop {0}",
        volume.cube
    );
    Err(Failure::new(ErrorCode::Conflict, text))
}
