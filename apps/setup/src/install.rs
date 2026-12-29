//! Installs Qubefabric.

use std::fs::{self, DirBuilder, File, Permissions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};

use qf_quorum::{DEVICE, TpmCounter};
use qf_service::DATA;
use qf_types::{ErrorCode, Failure, OrFail};

use crate::place::{LINKS, MARK, NAMES, PROGRAMS, UNIT, UNIT_FILE, UNIT_TEXT};
use crate::remove::{clean, forget_counter};
use crate::start_over::{administrator, apply};
use crate::{confirm, place, say, system};

/// Shows what would be installed, asks and installs it.
pub fn install(name: &str, key: &Path, chip: bool) -> Result<(), Failure> {
    system::as_root()?;
    let account = administrator(name, key)?;
    let programs = check()?;
    let chip = chip && Path::new(DEVICE).exists();
    let protection = if chip {
        "one counter in the security chip notices a reset to an older state"
    } else {
        "NONE, no security chip is used. After a restored backup, removed accounts\n\
         \u{20}         and keys would be valid again"
    };
    confirm(&format!(
        "Install   Qubefabric prototype, not released for operation\n\
         System    {}\n\
         Programs  {PROGRAMS}, linked as {} and {}\n\
         Start     one entry in systemd, {UNIT}. It starts qf-host together\n\
         \u{20}         with the server, and qf-host starts the other services\n\
         Services  qf-host as root. qf-api, qf-audit, qf-issuer and qf-local each with a\n\
         \u{20}         user number of its own that nobody can sign in with\n\
         Data      {DATA}\n\
         Reset     {protection}\n\
         Network   nothing is opened\n\
         Admin     {} with key {}\n\
         Unchanged packages, users and settings of this server",
        system::name(),
        LINKS[0].0,
        LINKS[1].0,
        account.name,
        account.key.fingerprint(),
    ))?;
    // Time has passed while the person was reading.
    if check()? != programs {
        let text = "the server has changed, please look again";
        return Err(Failure::new(ErrorCode::Stale, text));
    }
    let done = copy(&programs)
        .or_fail(ErrorCode::Unavailable, "cannot copy the programs")
        .and_then(|()| {
            if chip {
                create_counter()
            } else {
                forget_counter()
            }
        })
        .and_then(|()| start())
        .and_then(|()| apply(&account, "install"));
    if let Err(failure) = done {
        // Leaves nothing half done. The first failure counts.
        let rest = clean().err().map(|rest| format!("\nAlso: {rest}"));
        let text = format!(
            "{failure}\nEverything was removed again{}",
            rest.unwrap_or_default()
        );
        return Err(Failure::new(failure.code(), text));
    }
    say(&format!(
        "Installed. {name} can sign in now, without root rights:\n  qf login {name} --key <file>"
    ));
    Ok(())
}

/// Makes sure that the installation can succeed. Writes nothing. Returns the
/// programs to be copied.
fn check() -> Result<Vec<PathBuf>, Failure> {
    let foreign = place::foreign();
    if !foreign.is_empty() {
        let text = format!(
            "this does not belong to Qubefabric and is in the way: {}",
            foreign.join(", ")
        );
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    if place::is_installed() || place::exists(DATA) {
        let text = "there is an installation or the rest of one already. To remove it: \
                    qf-setup remove";
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    let missing = system::missing();
    if !missing.is_empty() {
        let text = format!("this server lacks {}", missing.join(", "));
        return Err(Failure::new(ErrorCode::Unavailable, text));
    }
    let what = "cannot find the programs";
    let own = std::env::current_exe().or_fail(ErrorCode::Unavailable, what)?;
    let programs: Vec<PathBuf> = NAMES.iter().map(|name| own.with_file_name(name)).collect();
    match programs.iter().find(|path| !path.is_file()) {
        None => Ok(programs),
        Some(path) => {
            let text = format!("the program {} is missing", path.display());
            Err(Failure::new(ErrorCode::Unavailable, text))
        }
    }
}

fn copy(programs: &[PathBuf]) -> io::Result<()> {
    let folder = Path::new(PROGRAMS);
    DirBuilder::new()
        .recursive(true)
        .mode(0o755)
        .create(folder)?;
    fs::set_permissions(folder, Permissions::from_mode(0o755))?;
    File::create_new(MARK)?;
    for program in programs {
        let target = folder.join(program.file_name().unwrap_or_default());
        fs::copy(program, &target)?;
        fs::set_permissions(&target, Permissions::from_mode(0o755))?;
        File::open(&target)?.sync_all()?;
    }
    for (link, target) in LINKS {
        if let Some(folder) = Path::new(link).parent() {
            fs::create_dir_all(folder)?;
        }
        symlink(target, link)?;
    }
    fs::write(UNIT_FILE, UNIT_TEXT)?;
    fs::set_permissions(UNIT_FILE, Permissions::from_mode(0o644))
}

fn create_counter() -> Result<(), Failure> {
    let counter = TpmCounter::device().and_then(TpmCounter::create);
    counter.map(|_| ()).map_err(|failure| {
        let text = format!("{failure}\nTo install without this protection, add: --without-chip");
        Failure::new(failure.code(), text)
    })
}

fn start() -> Result<(), Failure> {
    system::systemctl(&["daemon-reload"])?;
    system::systemctl(&["enable", "--now", UNIT])?;
    // The first question waits until the service answers.
    for _ in 0..100 {
        if qf_quorum::read().is_ok() {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    qf_quorum::read().map(|_| ())
}
