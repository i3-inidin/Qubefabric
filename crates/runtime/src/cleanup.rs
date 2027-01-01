//! Removes what is left of a run.

use qf_types::{ErrorCode, Failure};

use qf_volume::close_all;

use crate::cube::Cube;
use crate::extension::end_all;
use crate::group::{EndpointGroup, is_occupied, kill};
use crate::refresh::remove_places;
use crate::{bundle, given, runc};

/// Ends every process of the run and removes its files. Only after this
/// succeeded, a run may be called ended.
pub(crate) fn clean_up(cube: &Cube, instance: &str) -> Result<(), Failure> {
    // The program has ended. Whoever else has got into its group goes with it.
    kill(instance);
    runc::delete(cube, instance)?;
    // runc also reports success for a run it does not know. The kernel knows.
    if is_occupied(instance)? {
        let text = format!("processes of {instance} cannot be ended");
        return Err(Failure::new(ErrorCode::UnknownOutcome, text));
    }
    EndpointGroup::of(instance).end()?;
    remove_places(cube.name())?;
    // Whoever belongs to it still uses its volumes.
    end_all(cube)?;
    close_all(cube.name())?;
    given::remove(cube)?;
    bundle::remove(cube)
}
