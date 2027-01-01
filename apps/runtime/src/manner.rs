//! How websites treat their visitors: paths, who gets in, sizes and times.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use qf_capability::{Manner, Site, Wanted};
use qf_crypto::bytes::visitor_mark;
use qf_crypto::digest;
use qf_quorum::{Change, State, change, read};
use qf_service::DATA;
use qf_types::{ErrorCode, Failure, Id, OrFail};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::care::{load, save};
use crate::sites::{alone, find, settle, with};
use crate::tell::{tell, unknown_cube};
use crate::unknown;

/// Envoy only knows a weak form of a stored password, so it must not be short.
const SHORTEST: usize = 10;
const LONGEST: usize = 100;

/// Names of visitors with what proves their passwords.
pub type Visitors = BTreeMap<String, String>;

/// A name and a password, as they come with an order.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Entrant {
    account: String,
    password: String,
}

impl Entrant {
    fn parse(input: &[u8]) -> Result<Self, Failure> {
        let new: Self = serde_json::from_slice(input).or_fail(ErrorCode::Invalid, "visitor")?;
        expect_name(&new.account)?;
        let length = new.password.chars().count();
        if !(SHORTEST..=LONGEST).contains(&length) {
            let text = format!("the password must have {SHORTEST} to {LONGEST} characters");
            return Err(Failure::new(ErrorCode::Invalid, text));
        }
        Ok(new)
    }
}

fn expect_name(name: &str) -> Result<(), Failure> {
    let known = |byte: u8| byte.is_ascii_alphanumeric() || b"-_.@".contains(&byte);
    if (1..=64).contains(&name.len()) && name.bytes().all(known) {
        return Ok(());
    }
    let text = "the name of a visitor has letters, digits, dots, dashes and @";
    Err(Failure::new(ErrorCode::Invalid, text))
}

fn file(site: &str) -> PathBuf {
    // Names can be longer than a file name may be.
    let name = format!("{}.json", digest(site.as_bytes()).hex());
    Path::new(DATA).join("visitors").join(name)
}

/// Who gets into this website, if a password is needed.
pub fn visitors(site: &str) -> Result<Visitors, Failure> {
    Ok(load(&file(site))?.unwrap_or_default())
}

/// Lets exactly these in.
pub fn admit(site: &str, visitors: &Visitors) -> Result<(), Failure> {
    save(&file(site), visitors)
}

/// Nobody is needed any more for a website that is gone.
pub fn forget(site: &str) {
    let _ = fs::remove_file(file(site));
}

/// Changes with everything that an order depends on.
pub fn base(words: &[&str]) -> Result<String, Failure> {
    let [_, name, ..] = words else {
        return Err(unknown());
    };
    let state = read()?;
    let site = find(&state, name)?;
    let known: Vec<String> = visitors(name)?.into_keys().collect();
    let text = serde_json::to_vec(&(site, known)).or_fail(ErrorCode::Invalid, "website")?;
    Ok(digest(&text).to_string())
}

/// Says what an order would do.
pub fn check(words: &[&str], input: &[u8]) -> Result<String, Failure> {
    let state = read()?;
    match words {
        ["site-shape", name] => preview(&state, name, &wanted(input)?),
        ["site-visitor", name] => {
            let site = find(&state, name)?;
            let new = Entrant::parse(input)?;
            let effect = if visitors(name)?.contains_key(&new.account) {
                "the former password does not count any more"
            } else {
                "a further person gets in"
            };
            let note = if site.manner.login {
                ""
            } else {
                "\nNote      this website does not ask for passwords. That is a setting of its own"
            };
            Ok(format!(
                "Visitor   {} gets into https://{name} with this password\n\
                 Effect    {effect}{note}",
                new.account
            ))
        }
        ["site-visitor-remove", name, account] => {
            find(&state, name)?;
            if !visitors(name)?.contains_key(*account) {
                let text = format!("{name} knows nobody called {account}");
                return Err(Failure::new(ErrorCode::Invalid, text));
            }
            Ok(format!(
                "Remove    {account} from the visitors of https://{name}\n\
                 Effect    the next request needs another name and password"
            ))
        }
        _ => Err(unknown()),
    }
}

fn wanted(input: &[u8]) -> Result<Wanted, Failure> {
    serde_json::from_slice(input).or_fail(ErrorCode::Invalid, "website")
}

fn preview(state: &State, name: &str, wanted: &Wanted) -> Result<String, Failure> {
    let before = find(state, name)?;
    let after = before.with(wanted)?;
    if *before == after {
        let text = "the website is like that already";
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    let mut lines = vec![format!("Website   https://{name}")];
    let former = describe(before);
    for (key, value) in describe(&after) {
        let old = former.iter().find(|one| one.0 == key);
        let change = match old {
            Some((_, old)) if *old != value => format!("\n{:10}until now: {old}", ""),
            _ => String::new(),
        };
        lines.push(format!("{key:<10}{value}{change}"));
    }
    let manner = &after.manner;
    if manner.login && visitors(name)?.is_empty() {
        lines.push(format!(
            "WARNING   nobody has a password yet, so nobody gets in: qf site visitor {name} <name>"
        ));
    }
    let target = manner.onward.as_deref();
    if target == Some(name) {
        let text = "a website cannot send its visitors to itself";
        return Err(Failure::new(ErrorCode::Invalid, text));
    }
    if manner.strict && !before.manner.strict {
        lines.push(
            "Note      browsers remember that for a year. Until then, the name only works with\n\
             \u{20}         a valid certificate"
                .to_owned(),
        );
    }
    for cube in after.cubes() {
        if !before.cubes().contains(&cube) {
            lines.push(format!(
                "Permitted ingress -> {cube}{}",
                unknown_cube(cube)?
            ));
        }
    }
    Ok(lines.join("\n"))
}

/// Everything about it in lines: what, and how it is.
fn describe(site: &Site) -> Vec<(&'static str, String)> {
    let Manner {
        paths,
        from,
        login,
        upload_mib,
        answer_seconds,
        silence_seconds,
        onward,
        strict,
    } = &site.manner;
    let list = |all: &[String]| all.join(", ");
    let paths: Vec<String> = paths.iter().map(ToString::to_string).collect();
    let from: Vec<String> = from.iter().map(ToString::to_string).collect();
    let who = match (from.is_empty(), login) {
        (true, false) => "everybody".to_owned(),
        (true, true) => "whoever has a password".to_owned(),
        (false, false) => format!("everybody from {}", list(&from)),
        (false, true) => format!("whoever has a password, from {}", list(&from)),
    };
    let or = |number: &Option<u32>, unit: &str, usual: &str| {
        number.map_or_else(|| usual.to_owned(), |number| format!("{number} {unit}"))
    };
    vec![
        ("Pages", format!("from {}:{}", site.cube, site.port)),
        (
            "Paths",
            if paths.is_empty() {
                "none from other Cubes".to_owned()
            } else {
                list(&paths)
            },
        ),
        ("Visitors", who),
        ("Uploads", or(upload_mib, "MiB at most", "of any size")),
        (
            "Answers",
            or(answer_seconds, "seconds at most", "may take any time"),
        ),
        (
            "Silence",
            or(silence_seconds, "seconds at most", "300 seconds at most"),
        ),
        (
            "Sends on",
            onward
                .as_ref()
                .map_or_else(|| "nobody".to_owned(), |to| format!("all to https://{to}")),
        ),
        (
            "Browsers",
            if *strict {
                "only use encrypted connections for a year"
            } else {
                "decide themselves"
            }
            .to_owned(),
        ),
    ]
}

/// The same as data for the web interface.
pub fn data(site: &Site) -> Value {
    let manner = &site.manner;
    let known = visitors(&site.name).unwrap_or_default();
    json!({
        "paths": manner.paths.iter().map(ToString::to_string).collect::<Vec<_>>(),
        "from": manner.from.iter().map(ToString::to_string).collect::<Vec<_>>(),
        "login": manner.login,
        "visitors": known.keys().collect::<Vec<_>>(),
        "upload": manner.upload_mib,
        "answer": manner.answer_seconds,
        "silence": manner.silence_seconds,
        "onward": manner.onward,
        "strict": manner.strict,
    })
}

/// Carries an order out.
pub fn run(words: &[&str], input: &[u8]) -> Result<String, Failure> {
    match words {
        ["site-shape", name] => {
            let after = {
                let state = read()?;
                find(&state, name)?.with(&wanted(input)?)?
            };
            shape(&after)
        }
        ["site-visitor", name] => {
            let new = Entrant::parse(input)?;
            change_visitors(name, |all| {
                all.insert(new.account.clone(), visitor_mark(&new.password));
            })?;
            Ok(format!("{} gets into https://{name}", new.account))
        }
        ["site-visitor-remove", name, account] => {
            change_visitors(name, |all| {
                all.remove(*account);
            })?;
            Ok(format!(
                "{account} does not get into https://{name} any more"
            ))
        }
        _ => Err(unknown()),
    }
}

fn change_visitors(name: &str, change: impl FnOnce(&mut Visitors)) -> Result<(), Failure> {
    let _lock = alone()?;
    let state = read()?;
    find(&state, name)?;
    let mut all = visitors(name)?;
    change(&mut all);
    admit(name, &all)?;
    match settle(&state).first() {
        None => Ok(()),
        Some(problem) => Err(Failure::new(ErrorCode::Unavailable, problem)),
    }
}

/// Puts a changed website in place of the one with the same name.
pub fn shape(after: &Site) -> Result<String, Failure> {
    let lock = alone()?;
    let before = find(&read()?, &after.name)?.clone();
    let state = change(Change::ShapeSite(after.clone()))?;
    let ingress = Id::ingress();
    let mut names: BTreeSet<&Id> = before.cubes().into_iter().collect();
    names.extend(after.cubes());
    names.insert(&ingress);
    let names: Vec<&Id> = names.into_iter().collect();
    // First the ways to new pages, then the program that uses them.
    let told = tell(&names);
    let left = settle(&state);
    drop(lock);
    let text = format!("https://{} is as decided", after.name);
    told.withdrawn(&with(&text, &left))
}

/// Takes the paths away that lead to a Cube which is about to be deleted.
pub fn without(state: &State, cube: &Id) -> Vec<Site> {
    let concerned = state.sites.iter().filter(|site| site.cube != *cube);
    let concerned = concerned.filter(|site| site.cubes().contains(&cube));
    concerned
        .map(|site| {
            let mut site = site.clone();
            site.manner.paths.retain(|branch| branch.cube != *cube);
            site
        })
        .collect()
}
