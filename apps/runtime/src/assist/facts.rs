//! What the model gets to know about this server.

use qf_runtime::{Cube, output, status};
use qf_types::Failure;

use super::Question;
use crate::{care, connections, server};

/// Most characters about everything. Models have limits, and each character costs.
const MOST: usize = 60_000;
/// Lines of the output of a Cube.
const LINES: usize = 80;

/// What a person could read here as well. Settings of Cubes are left out, because
/// passwords can be among them.
pub fn collect(question: &Question) -> Result<String, Failure> {
    let mut parts = vec![format!("# This server\n{}", server::describe()?)];
    for cube in Cube::all()? {
        let about = match status(&cube) {
            Ok(report) => report.to_string(),
            Err(failure) => failure.to_string(),
        };
        let about = format!("# Cube {}\n{about}", cube.name());
        if cube.name().as_str() != question.cube {
            parts.push(about);
            continue;
        }
        // What matters most comes first, in case the end has to be cut off.
        let mut more = vec![about, connections::about(cube.name())?];
        more.extend(care::run(&["care", cube.name().as_str()]).ok());
        if question.output {
            let words = output(&cube, LINES, "")?;
            more.push(format!("# Latest output of {}\n{words}", cube.name()));
        }
        parts.insert(1, more.join("\n"));
    }
    Ok(parts.join("\n\n").chars().take(MOST).collect())
}
