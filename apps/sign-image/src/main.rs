//! `qf-sign-image`, the operator's place for signing images.
//!
//! It needs no root rights and no server. It is best used on a computer that
//! runs no Cubes, because whoever has the key decides what may run.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::process::ExitCode;

use qf_crypto::SigningKey;
use qf_types::{ErrorCode, Failure, OrFail};

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect();
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let result = match words.as_slice() {
        ["key", file] => create_key(Path::new(file)),
        ["sign", images, key] => sign(Path::new(images), Path::new(key)),
        _ => Err(Failure::new(ErrorCode::Invalid, "please use qf")),
    };
    let written = match &result {
        Ok(text) => writeln!(std::io::stdout(), "{text}"),
        Err(failure) => writeln!(std::io::stderr(), "{failure}"),
    };
    if result.is_ok() && written.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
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

fn sign(images: &Path, file: &Path) -> Result<String, Failure> {
    let what = "signing key";
    let mode = fs::metadata(file).or_fail(ErrorCode::Invalid, what)?.mode();
    if mode & 0o077 != 0 {
        let text = "other users can read this signing key, use: chmod 600";
        return Err(Failure::new(ErrorCode::Denied, text));
    }
    let key = SigningKey::from_pem(&fs::read(file).or_fail(ErrorCode::Invalid, what)?)?;
    let approval = qf_supply::sign(images, &key)?;
    Ok(format!(
        "signed image {}\nwith key     {}",
        approval.digest(),
        approval.signer()
    ))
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
