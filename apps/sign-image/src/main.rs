//! `qf-sign-image`, the operator's place for signing images.
//!
//! Before it signs, it shows what is known about the image: its packages and
//! their known weaknesses. The operator decides.
//!
//! It needs no root rights and no server. It is best used on a computer that
//! runs no Cubes, because whoever has the key decides what may run.

mod weakness;

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::process::ExitCode;

use qf_crypto::SigningKey;
use qf_supply::{Acceptance, Weaknesses, inspect};
use qf_types::{ErrorCode, Failure, OrFail, printable};

/// Exit code that `qf` promises for functions that are still missing.
const NOT_AVAILABLE: u8 = 3;

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect();
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let result = match words.as_slice() {
        ["key", file] => create_key(Path::new(file)),
        ["sign", images, key, source, mode @ ("online" | "offline")] => {
            sign(Path::new(images), Path::new(key), source, *mode == "online")
        }
        _ => Err(Failure::new(ErrorCode::Invalid, "please use qf")),
    };
    match result {
        Ok(text) => match writeln!(std::io::stdout(), "{}", printable(&text)) {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::FAILURE,
        },
        Err(failure) => {
            let text = printable(&failure.to_string());
            let _ = writeln!(std::io::stderr(), "{text}");
            if failure.is_missing_function() {
                ExitCode::from(NOT_AVAILABLE)
            } else {
                ExitCode::FAILURE
            }
        }
    }
}

fn create_key(file: &Path) -> Result<String, Failure> {
    let key = SigningKey::generate()?;
    let public = key.public()?;
    let public_file = file.with_extension("pub.pem");
    // Never overwrites: an existing key may be the only one a server trusts.
    write_new(file, 0o600, &key.to_pem()?)?;
    write_new(&public_file, 0o644, &public.to_pem()?)?;
    Ok(format!(
        "created key {}\nkeep secret  {}\nfor servers  {}",
        public.fingerprint(),
        file.display(),
        public_file.display()
    ))
}

fn sign(images: &Path, file: &Path, source: &str, online: bool) -> Result<String, Failure> {
    let what = "signing key";
    let mode = fs::metadata(file).or_fail(ErrorCode::Invalid, what)?.mode();
    if mode & 0o077 != 0 {
        let text = "other users can read this signing key, use: chmod 600";
        return Err(Failure::new(ErrorCode::Denied, text));
    }
    let key = SigningKey::from_pem(&fs::read(file).or_fail(ErrorCode::Invalid, what)?)?;
    let image = inspect(images)?;
    let weaknesses = if online {
        weakness::look_up(image.contents())?
    } else {
        let reason = "the operator chose --offline".to_owned();
        Weaknesses::NotChecked { reason }
    };
    let acceptance = image.accept(source, weaknesses)?;
    confirm(&describe(&acceptance))?;
    let approval = image.sign(acceptance, &key)?;
    Ok(format!(
        "signed image {}\nwith key     {}",
        approval.digest(),
        approval.signer()
    ))
}

/// Everything the operator should know before deciding.
fn describe(acceptance: &Acceptance) -> String {
    let mut text = format!("Image     {}\n{acceptance}", acceptance.image);
    if let Weaknesses::Checked { found, .. } = &acceptance.weaknesses {
        let mut counts = BTreeMap::new();
        for one in found {
            *counts.entry((&one.component, &one.version)).or_insert(0) += 1;
        }
        for ((name, version), count) in counts {
            text = format!("{text}\n          {count:>4} in {name} {version}");
        }
    }
    for (name, value) in &acceptance.claims {
        text = format!("{text}\nClaims    {name} = {value}");
    }
    text
}

fn confirm(text: &str) -> Result<(), Failure> {
    // Parts of it come from the image, which nobody trusts yet.
    let text = printable(text);
    let mut output = std::io::stdout();
    write!(
        output,
        "{text}\n\nAccept this image and sign it? Type yes: "
    )
    .and_then(|()| output.flush())
    .or_fail(ErrorCode::Unavailable, "cannot write")?;
    let mut answer = String::new();
    let read = std::io::stdin().read_line(&mut answer);
    read.or_fail(ErrorCode::Unavailable, "cannot read")?;
    if answer.trim() == "yes" {
        return Ok(());
    }
    Err(Failure::new(ErrorCode::Denied, "nothing was signed"))
}

fn write_new(path: &Path, mode: u32, data: &[u8]) -> Result<(), Failure> {
    let what = format!("cannot create {}", path.display());
    OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(mode)
        .open(path)
        .and_then(|mut file| {
            file.write_all(data)?;
            file.sync_all()
        })
        .or_fail(ErrorCode::Invalid, &what)
}
