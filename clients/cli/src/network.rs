//! Commands about connections, inside of the server and with the internet.

use qf_protocol::{Command, Order};
use qf_types::Id;

use crate::command::{Action, Draft, options, unknown};
use crate::website::website;

const SITE_EXAMPLE: &str =
    "qf site add www.example.org --to web:8080 --certificate www.pem --key www.key";
const CERTIFICATE_EXAMPLE: &str =
    "qf site certificate www.example.org --certificate www.pem --key www.key";
const ADDRESS_EXAMPLE: &str =
    "qf address set qubefabric.example.org --certificate qf.pem --key qf.key";
const ALLOW_EXAMPLE: &str = "qf connection allow --from app --to db --port 5432";
const WITHDRAW_EXAMPLE: &str = "qf connection withdraw --from app --to db --port 5432";
const LIMIT_EXAMPLE: &str = "qf internet limit --memory 1024 --processor 200";
const PORT_EXAMPLE: &str = "qf port open 25 --to mail:2525";

/// Permissions between Cubes.
pub fn connection(words: &[&str]) -> Action {
    let read = |rest: &[&str], example, draft: fn([String; 3]) -> Draft| match options(
        rest,
        ["--from", "--to", "--port"],
        example,
    ) {
        Ok(values) => Action::Change(draft(values)),
        Err(text) => Action::Refuse(text),
    };
    match words {
        ["allow", rest @ ..] => read(rest, ALLOW_EXAMPLE, Draft::Allow),
        ["withdraw", rest @ ..] => read(rest, WITHDRAW_EXAMPLE, Draft::Withdraw),
        ["list"] => Action::Ask(Command::Connections),
        ["log", cube] => Action::Ask(Command::ConnectionLog {
            cube: (*cube).to_owned(),
        }),
        _ => unknown(),
    }
}

/// What Cubes may reach on the internet.
pub fn internet(words: &[&str]) -> Action {
    let target = |cube: &str, to: &str| [cube.to_owned(), to.to_owned()];
    match words {
        ["allow", cube] => Action::Change(Draft::AllowInternet(target(cube, "*"))),
        ["allow", cube, "--to", to] => Action::Change(Draft::AllowInternet(target(cube, to))),
        ["withdraw", cube] => Action::Change(Draft::WithdrawInternet(target(cube, "*"))),
        ["withdraw", cube, "--to", to] => Action::Change(Draft::WithdrawInternet(target(cube, to))),
        ["limit", rest @ ..] => match options(rest, ["--memory", "--processor"], LIMIT_EXAMPLE) {
            Ok([memory, processor]) => {
                Action::Change(Draft::Plain(Order::LimitGateway { memory, processor }))
            }
            Err(text) => Action::Refuse(text),
        },
        ["restart"] => Action::Change(Draft::Plain(Order::RestartGateway)),
        ["list"] => Action::Ask(Command::Internet),
        ["log"] => Action::Ask(Command::ConnectionLog {
            cube: Id::internet().to_string(),
        }),
        _ => unknown(),
    }
}

/// Ports of the server that lead to a Cube.
pub fn port(words: &[&str]) -> Action {
    let (port, to, proxy_protocol) = match words {
        ["open", port, "--to", to] => (port, to, false),
        ["open", port, "--to", to, "--proxy-protocol"] => (port, to, true),
        ["close", port] => return Action::Change(Draft::ClosePort((*port).to_owned())),
        _ => return unknown(),
    };
    match place(to, PORT_EXAMPLE) {
        Ok(to) => Action::Change(Draft::OpenPort {
            port: (*port).to_owned(),
            to,
            proxy_protocol,
        }),
        Err(text) => Action::Refuse(text),
    }
}

/// Reads a Cube with one of its ports.
fn place(text: &str, example: &str) -> Result<[String; 2], String> {
    let parts = text.split_once(':');
    parts
        .map(|(cube, port)| [cube.to_owned(), port.to_owned()])
        .ok_or_else(|| format!("{text:?} names no port of the Cube. For example:\n  {example}"))
}

/// Websites.
pub fn site(words: &[&str]) -> Action {
    let draft = match words {
        ["add", name, "--to", to, "--automatic"] => {
            let to = place(to, SITE_EXAMPLE);
            to.map(|to| Draft::AddSite {
                name: (*name).to_owned(),
                to,
                proof: None,
            })
        }
        ["certificate", name, "--automatic"] => Ok(Draft::SetCertificate((*name).to_owned(), None)),
        ["authority", address] => Ok(Draft::SetAuthority((*address).to_owned(), None)),
        ["authority", address, "--certificate", file] => Ok(Draft::SetAuthority(
            (*address).to_owned(),
            Some((*file).to_owned()),
        )),
        ["add", name, rest @ ..] => {
            let values = options(rest, ["--to", "--certificate", "--key"], SITE_EXAMPLE);
            values.and_then(|[to, certificate, key]| {
                Ok(Draft::AddSite {
                    name: (*name).to_owned(),
                    to: place(&to, SITE_EXAMPLE)?,
                    proof: Some([certificate, key]),
                })
            })
        }
        ["certificate", name, rest @ ..] => {
            let files = options(rest, ["--certificate", "--key"], CERTIFICATE_EXAMPLE);
            files.map(|files| Draft::SetCertificate((*name).to_owned(), Some(files)))
        }
        ["remove", name] => Ok(Draft::RemoveSite((*name).to_owned())),
        ["change" | "visitor", ..] => return website(words),
        ["list"] => return Action::Ask(Command::Sites),
        _ => return unknown(),
    };
    draft.map_or_else(Action::Refuse, Action::Change)
}

/// Where the web interface is reached from the internet.
pub fn address(words: &[&str]) -> Action {
    match words {
        ["set", name] => Action::Change(Draft::SetAddress((*name).to_owned(), None)),
        ["set", name, rest @ ..] => {
            match options(rest, ["--certificate", "--key"], ADDRESS_EXAMPLE) {
                Ok(files) => Action::Change(Draft::SetAddress((*name).to_owned(), Some(files))),
                Err(text) => Action::Refuse(text),
            }
        }
        ["clear"] => Action::Change(Draft::Plain(Order::ClearAddress)),
        _ => unknown(),
    }
}
