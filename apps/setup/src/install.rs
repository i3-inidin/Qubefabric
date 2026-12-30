//! Installs Qubefabric.

use std::fs::{self, DirBuilder, File, Permissions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt, symlink};
use std::path::Path;
use std::time::{Duration, Instant};

use qf_chip::{Chip, DEVICE};
use qf_protocol::WEB_PORT;
use qf_quorum::TpmCounter;
use qf_service::DATA;
use qf_types::{ErrorCode, Failure, OrFail};

use crate::place::{LINKS, MARK, PROGRAMS, UNIT};
use crate::remove::clean;
use crate::start_over::{administrator, apply};
use crate::version::Version;
use crate::{confirm, place, say, system};

/// How long the services may take to answer for the first time.
const PATIENCE: Duration = Duration::from_secs(10);

/// Shows what would be installed, asks and installs it.
pub fn install(name: &str, key: &Path, chip: bool) -> Result<(), Failure> {
    system::as_root()?;
    let account = administrator(name, key)?;
    let version = check()?;
    if chip && !Path::new(DEVICE).exists() {
        let text = "this server has no usable security chip (TPM 2.0). Without one, nobody \
                    notices when an older state is brought back. After restoring a backup, \
                    everything must then be set up anew: qf-setup start-over\n\
                    To install under this condition, add: --without-chip";
        return Err(Failure::new(ErrorCode::MissingProof, text));
    }
    let protection = if chip {
        "one counter in the security chip notices a reset to an older state"
    } else {
        "NONE, no security chip is used. After a restored backup, removed accounts\n\
         \u{20}         and keys would be valid again. Run qf-setup start-over then"
    };
    confirm(&format!(
        "Install   Qubefabric prototype, not released for operation\n\
         System    {}\n\
         Programs  {PROGRAMS}, linked as {} and {}\n\
         Start     one entry in systemd, {UNIT}. It starts qf-host together\n\
         \u{20}         with the server, and qf-host starts the other services\n\
         Services  qf-host as root. qf-api, qf-audit, qf-issuer, qf-keys, qf-local and qf-web each with a\n\
         \u{20}         user number of its own that nobody can sign in with\n\
         Data      {DATA}\n\
         Reset     {protection}\n\
         Network   the web interface answers on port {WEB_PORT}, but only on this server\n\
         Admin     {} with key {}\n\
         Unchanged packages, users and settings of this server",
        system::name(),
        LINKS[0].0,
        LINKS[1].0,
        account.name,
        account.key.fingerprint(),
    ))?;
    // Time has passed while the person was reading.
    if check()? != version {
        let text = "the server has changed, please look again";
        return Err(Failure::new(ErrorCode::Stale, text));
    }
    let done = copy(&version, chip)
        .or_fail(ErrorCode::Unavailable, "cannot copy the programs")
        .and_then(|()| if chip { create_counter() } else { Ok(()) })
        .and_then(|()| start())
        .and_then(|()| apply(&account, "install"))
        .and_then(|state| {
            if state.protected == chip {
                return Ok(());
            }
            let text = "the services cannot use the security chip, so the promised \
                        protection is missing";
            Err(Failure::new(ErrorCode::MissingProof, text))
        });
    if let Err(failure) = done {
        // Leaves nothing half done. The first failure counts.
        let text = match clean(&[]) {
            Ok(notes) => {
                let mut lines = vec![format!("{failure}\nEverything was removed again")];
                lines.extend(notes);
                lines.join("\n")
            }
            Err(rest) => format!("{failure}\nIt could not be removed again: {rest}"),
        };
        return Err(Failure::new(failure.code(), text));
    }
    say(&format!(
        "Installed. {name} can sign in now, without root rights:\n  qf login {name} --key <file>"
    ));
    Ok(())
}

/// Makes sure that the installation can succeed. Writes nothing. Returns the
/// version to be installed.
fn check() -> Result<Version, Failure> {
    let foreign = place::foreign();
    if !foreign.is_empty() {
        let text = format!(
            "this does not belong to Qubefabric and is in the way: {}",
            foreign.join(", ")
        );
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    if place::has_rest() {
        let text = "there is an installation or the rest of one already. To remove it: \
                    qf-setup remove";
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    let missing = system::missing();
    if !missing.is_empty() {
        let text = format!("this server lacks {}", missing.join(", "));
        return Err(Failure::new(ErrorCode::Unavailable, text));
    }
    Version::own()
}

fn copy(version: &Version, chip: bool) -> io::Result<()> {
    let folder = Path::new(PROGRAMS);
    DirBuilder::new()
        .recursive(true)
        .mode(0o755)
        .create(folder)?;
    fs::set_permissions(folder, Permissions::from_mode(0o755))?;
    if let Err(error) = create(MARK, "") {
        // Without the mark, nobody would recognize the folder later.
        let _ = fs::remove_dir(folder);
        return Err(error);
    }
    version.install(&place::unit(chip))?.choose(None)?;
    for (link, target) in LINKS {
        if let Some(folder) = Path::new(link).parent() {
            fs::create_dir_all(folder)?;
        }
        symlink(target, link)?;
    }
    Ok(())
}

/// Creates a file completely or not at all: on a full disk, half a file would
/// stay behind that nobody recognizes as our own.
fn create(path: &str, text: &str) -> io::Result<()> {
    let mut file = File::create_new(path)?;
    let written = file
        .write_all(text.as_bytes())
        .and_then(|()| file.sync_all());
    if written.is_err() {
        let _ = fs::remove_file(path);
    }
    written
}

fn create_counter() -> Result<(), Failure> {
    let counter = Chip::device().and_then(TpmCounter::create);
    counter.map(|_| ()).map_err(|failure| {
        let text = format!("{failure}\nTo install without this protection, add: --without-chip");
        Failure::new(failure.code(), text)
    })
}

fn start() -> Result<(), Failure> {
    system::systemctl(&["daemon-reload"])?;
    system::systemctl(&["enable", "--now", UNIT])?;
    // The first question waits until the service answers.
    let started = Instant::now();
    loop {
        match qf_quorum::read() {
            Ok(_) => return Ok(()),
            Err(failure) if started.elapsed() > PATIENCE => return Err(failure),
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
}
