//! Whose endpoint it is.

use std::path::PathBuf;
use std::process::Command;

use qf_service::{ENDPOINTS, GATEWAY, endpoint_user};
use qf_types::{ErrorCode, Failure, Id};

use crate::cube::Cube;

/// Changes the user of a program and leaves it nothing but the named rights.
const SETPRIV: &str = "/usr/bin/setpriv";

/// Everything that tells one endpoint from another.
pub(crate) struct Post {
    /// The service it speaks for.
    pub(crate) service: Id,
    /// Name of the run.
    pub(crate) instance: String,
    /// Where its notes go.
    pub(crate) log: PathBuf,
    pub(crate) kind: Kind,
    /// Most bytes per second in each direction, if there is a limit.
    pub(crate) pace: Option<u64>,
}

/// Where it works.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Kind {
    /// In the network of the Cube whose first process this is. The user numbers
    /// of the Cube begin with the second number.
    Cube(i32, u32),
    /// In the network of the server.
    Gateway,
}

impl Post {
    /// The endpoint of a Cube that carries so many bytes per second at most.
    pub(crate) fn of(
        cube: &Cube,
        instance: &str,
        process: i32,
        first_user: u32,
        pace: Option<u64>,
    ) -> Self {
        Self {
            service: cube.name().clone(),
            instance: instance.to_owned(),
            log: cube.connections_file(),
            kind: Kind::Cube(process, first_user),
            pace,
        }
    }

    /// The program with a user number of its own and without any rights. The
    /// gateway may open the ports below 1024.
    pub(crate) fn command(&self) -> Result<Command, Failure> {
        use std::os::unix::process::CommandExt;

        let what = "cannot start the endpoint";
        let own = std::env::current_exe()
            .map_err(|error| Failure::new(ErrorCode::Unavailable, format!("{what}: {error}")))?;
        Ok(match self.kind {
            Kind::Cube(_, first_user) => {
                let mut command = Command::new(own.with_file_name("qf-endpoint"));
                // Also takes away all further groups.
                command.uid(endpoint_user(first_user)).gid(ENDPOINTS);
                command.args(self.pace.map(|pace| pace.to_string()));
                command
            }
            Kind::Gateway => {
                let mut command = Command::new(SETPRIV);
                command
                    .arg(format!("--reuid={GATEWAY}"))
                    .arg(format!("--regid={ENDPOINTS}"))
                    .arg("--clear-groups")
                    .arg("--no-new-privs")
                    .args(
                        ["--bounding-set", "--inh-caps", "--ambient-caps"]
                            .map(|set| format!("{set}=-all,+net_bind_service")),
                    )
                    .arg(own.with_file_name("qf-gateway"));
                command
            }
        })
    }
}
