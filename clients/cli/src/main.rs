//! `qf`, the command line of Qubefabric.
//!
//! It needs no root rights and decides nothing: it shows what the server
//! answers and passes on what the person confirms.

mod alert;
mod assistant;
mod backup;
mod care;
mod command;
mod cube;
mod external;
mod help;
mod image;
mod kms;
mod log;
mod machine;
mod network;
mod server;
mod session;
mod storage;
mod terminal;
mod upkeep;
mod website;

use std::io::ErrorKind;
use std::path::Path;
use std::process::{Command, ExitCode};

use command::{Action, Draft};
use qf_protocol::{CopyOrder, Order, ServerOrder, SiteOrder, exit};
use qf_types::{ErrorCode, Failure, OrFail};

const USAGE: u8 = 2;

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect();
    let result = match command::decide(&arguments) {
        // A closed pipe must not turn a failure into a success.
        Action::Show(text) => terminal::say(&text).map(|()| 0),
        Action::Refuse(text) => {
            terminal::warn(&text);
            Ok(USAGE)
        }
        Action::Sign(words) => sign(&words),
        Action::CreateKey(file) => server::create_key(Path::new(&file)),
        Action::SignIn { account, key } => server::sign_in(&account, Path::new(&key)),
        Action::SignOut => server::sign_out(),
        Action::Ask(command) => server::ask(&command),
        Action::Change(draft) => complete(draft).and_then(server::change),
    };
    ExitCode::from(result.unwrap_or_else(|failure| {
        terminal::warn(&failure.to_string());
        exit::FAILED
    }))
}

/// Asks for the passphrase of an export, and twice for a new one.
fn lock(mut order: CopyOrder) -> Result<CopyOrder, Failure> {
    if let CopyOrder::ExportCube { passphrase, .. } | CopyOrder::ImportCube { passphrase, .. } =
        &mut order
    {
        *passphrase = terminal::secret("Passphrase of the export: ")?;
    }
    if let CopyOrder::ExportCube { passphrase, .. } = &order
        && terminal::secret("Once more: ")? != *passphrase
    {
        let text = "these were two different passphrases";
        return Err(Failure::new(ErrorCode::Invalid, text));
    }
    Ok(order)
}

/// Replaces file names by what the files contain. The server never opens a file
/// just because its name was mentioned, except for the image folder.
fn complete(draft: Draft) -> Result<Order, Failure> {
    Ok(match draft {
        Draft::Start {
            cube,
            manifest,
            images,
        } => {
            let images = full_path(&images, "image folder")?;
            Order::StartCube {
                cube,
                manifest: read(&manifest, "Cube manifest")?,
                images,
            }
        }
        Draft::Update {
            cube,
            manifest,
            images,
        } => Order::UpdateCube {
            cube,
            manifest: read(&manifest, "Cube manifest")?,
            images: full_path(&images, "image folder")?,
        },
        Draft::Plain(order) => order,
        Draft::Locked(order) => Order::Copies(lock(order)?),
        Draft::SetSecret(name) => Order::SetSecret {
            value: terminal::secret(&format!("Content of the secret {name}: "))?,
            name,
        },
        Draft::Stop { cube } => Order::StopCube { cube },
        Draft::ForceEnd { cube } => Order::ForceEnd { cube },
        Draft::Trust { file } => Order::TrustKey {
            key: read(&file, "public key")?,
        },
        Draft::Distrust { key } => Order::DistrustKey { key },
        Draft::Allow([from, to, port]) => Order::Allow { from, to, port },
        Draft::AllowInternet([cube, to]) => Order::AllowInternet { cube, to },
        Draft::WithdrawInternet([cube, to]) => Order::WithdrawInternet { cube, to },
        Draft::OpenPort {
            port,
            to: [cube, at],
            proxy_protocol,
        } => Order::OpenPort {
            port,
            cube,
            at,
            proxy_protocol,
        },
        Draft::ClosePort(port) => Order::ClosePort { port },
        Draft::AddSite {
            name,
            to: [cube, port],
            proof,
        } => {
            let [certificate, key] = pair(proof)?;
            Order::AddSite {
                name,
                cube,
                port,
                certificate,
                key,
            }
        }
        Draft::SetCertificate(name, proof) => {
            let [certificate, key] = pair(proof)?;
            Order::SetCertificate {
                name,
                certificate,
                key,
            }
        }
        Draft::SetAddress(name, proof) => {
            let [certificate, key] = pair(proof)?;
            Order::SetAddress {
                name,
                certificate,
                key,
            }
        }
        Draft::SetAuthority(address, file) => Order::SetAuthority {
            address,
            certificate: match file {
                Some(file) => read(&file, "certificate of the authority")?,
                None => String::new(),
            },
        },
        Draft::RemoveSite(name) => Order::RemoveSite { name },
        Draft::SetAlerts(receiver) => Order::SetAlerts {
            name: receiver.name,
            topics: receiver.topics,
            password: if receiver.account.is_empty() {
                String::new()
            } else {
                terminal::secret(&format!("Password of {}: ", receiver.account))?
            },
            address: receiver.address,
            from: receiver.from,
            to: receiver.to,
            account: receiver.account,
            certificate: match receiver.certificate {
                Some(file) => read(&file, "certificate")?,
                None => String::new(),
            },
        },
        Draft::SetVisitor(name, account) => {
            let question = format!("Password for {account}, at least 10 characters: ");
            Order::Site(SiteOrder::SetVisitor {
                name,
                account,
                password: terminal::secret(&question)?,
            })
        }
        Draft::ForwardLogs(to) => Order::Server(ServerOrder::ForwardLogs {
            password: if to.account.is_empty() && !to.token {
                String::new()
            } else {
                terminal::secret("Password or token of the other server: ")?
            },
            address: to.address,
            form: to.form,
            account: to.account,
            certificate: match to.certificate {
                Some(file) => read(&file, "certificate")?,
                None => String::new(),
            },
            audit: to.audit,
            output: to.output,
        }),
        Draft::SetKms(connect) => connect.complete()?,
        Draft::SetExternal(connect) => connect.complete()?,
        Draft::SetAssistant(model) => model.complete()?,
        Draft::DeleteVolume { cube, volume } => Order::DeleteVolume { cube, volume },
        Draft::InvitePasskey(name) => Order::InvitePasskey { name },
        Draft::RemovePasskey(name) => Order::RemovePasskey { name },
        Draft::AddAccount([account, key, roles]) => Order::AddAccount {
            account,
            key: read(&key, "public key")?,
            roles: list(&roles),
        },
        Draft::SetRoles([account, roles]) => Order::SetRoles {
            account,
            roles: list(&roles),
        },
        Draft::ReplaceKey(file) => Order::ReplaceKey {
            key: read(&file, "public key")?,
        },
        Draft::RemoveAccount(account) => Order::RemoveAccount { account },
        Draft::Withdraw([from, to, port]) => Order::Withdraw { from, to, port },
    })
}

fn read(file: &str, what: &str) -> Result<String, Failure> {
    std::fs::read_to_string(file).or_fail(ErrorCode::Invalid, what)
}

/// The content of a certificate and its private key. Without files both are empty,
/// and the server fetches a certificate.
fn pair(files: Option<[String; 2]>) -> Result<[String; 2], Failure> {
    let Some([certificate, key]) = files else {
        return Ok([const { String::new() }; 2]);
    };
    Ok([
        read(&certificate, "certificate")?,
        read(&key, "private key")?,
    ])
}

/// Names between commas. `none` stands for an empty list.
fn list(text: &str) -> Vec<String> {
    let names = text.split(',').map(str::trim);
    names
        .filter(|&name| name != "none")
        .map(str::to_owned)
        .collect()
}

/// The server has another working folder than this program.
fn full_path(folder: &str, what: &str) -> Result<String, Failure> {
    let folder = match std::fs::canonicalize(folder) {
        // The server may look into folders that this person may not.
        Err(error) if error.kind() == ErrorKind::PermissionDenied && folder.starts_with('/') => {
            folder.into()
        }
        folder => folder.or_fail(ErrorCode::Invalid, what)?,
    };
    folder.into_os_string().into_string().map_err(|_| {
        let text = format!("the path of the {what} has unusual characters");
        Failure::new(ErrorCode::Invalid, text)
    })
}

/// Calls the program for signing images that lies next to this one.
fn sign(words: &[String]) -> Result<u8, Failure> {
    let program = std::env::current_exe().map(|path| path.with_file_name("qf-sign-image"));
    let status = program.and_then(|path| Command::new(path).args(words).status());
    let status = status.or_fail(ErrorCode::Unavailable, "cannot run qf-sign-image")?;
    // Without an exit code it was ended from outside.
    let code = status.code().and_then(|code| u8::try_from(code).ok());
    Ok(code.unwrap_or(exit::FAILED))
}
