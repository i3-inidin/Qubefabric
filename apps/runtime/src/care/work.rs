//! The process that checks images and installs newer ones.

use std::collections::BTreeMap;
use std::path::Path;

use qf_audit::{Entry, Journal, Step, Writer};
use qf_runtime::{Cube, Manifest, STOCK, confine, consumed, manifest, order_update, quarantine};
use qf_supply::{Contents, Reference, contents};
use qf_types::{Digest, ErrorCode, Failure, Id, OrFail, now};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::JOB;
use super::seen::{Attempt, Seen, image, no_newer, tidy};
use super::settings::{Care, Reaction, Versions, load, place, save};
use crate::keys::trust;
use crate::{fetch, library};

/// How far the work is, and how the latest check went.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Last {
    /// When it began.
    pub begun: u64,
    /// When the latest one that got through began.
    pub succeeded: Option<u64>,
    /// What did not work.
    pub failure: Option<String>,
}

impl Last {
    /// The latest check.
    pub fn load() -> Self {
        let last = load(&place().join("last.json"));
        last.ok().flatten().unwrap_or_default()
    }

    fn save(&self) -> Result<(), Failure> {
        save(&place().join("last.json"), self)
    }
}

/// Does the work these words name.
pub fn work(words: &[&str]) -> Result<(), Failure> {
    let _lock = JOB.enter()?;
    let (begun, mut last) = (now(), Last::load());
    if words.len() == 1 {
        last.begun = begun;
        last.failure = Some("it was interrupted".to_owned());
        last.save()?;
    }
    JOB.note(&json!({ "detail": "beginning" }))?;
    JOB.started()?;
    let result = match words {
        ["care-work"] => check_all(),
        ["care-work", "install", name] => {
            let cube = crate::cube(name)?;
            install(&cube).map(|_| ())
        }
        _ => Err(crate::unknown()),
    };
    JOB.forget();
    if words.len() == 1 {
        last.failure = result.err().map(|failure| failure.to_string());
        if last.failure.is_none() {
            last.succeeded = Some(begun);
        }
        last.save()?;
    }
    Ok(())
}

/// Checks the images of all Cubes that run or are supposed to.
fn check_all() -> Result<(), Failure> {
    let mut all: BTreeMap<String, (Digest, Vec<Cube>)> = BTreeMap::new();
    for cube in Cube::all()? {
        let in_use = cube.is_wanted() || consumed(&cube).is_some();
        if let Some(image) = in_use.then(|| image(&cube).ok()).flatten() {
            let entry = all.entry(image.to_string());
            entry.or_insert((image, Vec::new())).1.push(cube);
        }
    }
    let used: Vec<&Digest> = all.values().map(|(image, _)| image).collect();
    tidy(&used);
    let mut problem = None;
    for (image, cubes) in all.values() {
        JOB.go_on()?;
        let names: Vec<&str> = cubes.iter().map(|cube| cube.name().as_str()).collect();
        JOB.note(&json!({ "detail": format!("the image of {}", names.join(", ")) }))?;
        match look(image, cubes) {
            Ok(seen) => {
                for cube in cubes {
                    if let Err(failure) = act(cube, image, &seen) {
                        problem = Some(format!("cube {}: {failure}", cube.name()));
                    }
                }
                problem = problem.or(seen.failure.or(seen.trouble));
            }
            Err(failure) => problem = Some(failure.to_string()),
        }
    }
    match problem {
        None => Ok(()),
        Some(text) => Err(Failure::new(ErrorCode::Unavailable, text)),
    }
}

/// Finds out everything about an image.
fn look(image: &Digest, cubes: &[Cube]) -> Result<Seen, Failure> {
    let stock = Path::new(STOCK);
    let approval = trust()?.approve(stock, image)?;
    let acceptance = approval.acceptance();
    let list = place()
        .join("packages")
        .join(format!("{}.json", image.hex()));
    let packages: Contents = match load(&list)? {
        Some(packages) => packages,
        None => {
            // That takes a while for large images, and never changes.
            let packages = contents(stock, &approval)?;
            save(&list, &packages)?;
            packages
        }
    };
    let before = Seen::of(image)?.unwrap_or_default();
    let known: Vec<&str> = before.found.iter().map(|one| one.id.as_str()).collect();
    let mut account = None;
    for cube in cubes {
        account = account.or(Care::of(cube.name())?.login()?);
    }
    let order = json!({
        "contents": packages,
        "known": known,
        "reference": reference(&acceptance.source).map(|found| found.to_string()),
        "account": account,
    });
    library::prepare()?;
    let folder = library::place().join("look");
    let answer = fetch::examine(&JOB, &folder, Some("look"), order.to_string().as_bytes())
        .and_then(|()| library::read(&folder.join("look.json")));
    let _ = library::clear(&folder);
    let answer = serde_json::from_slice(&answer?);
    let answer = answer.or_fail(ErrorCode::Invalid, "answer of qf-images")?;
    let seen = before.learn(acceptance, answer);
    seen.save(image)?;
    Ok(seen)
}

/// The name at a registry, if the image came from one and can have a newer version
/// there. People can write anything as its origin.
fn reference(source: &str) -> Option<Reference> {
    let reference = Reference::parse(source).ok()?;
    (reference.to_string() == source && reference.digest.is_none()).then_some(reference)
}

/// Does what somebody has decided for this case.
fn act(cube: &Cube, image: &Digest, seen: &Seen) -> Result<(), Failure> {
    let care = Care::of(cube.name())?;
    let newer = seen.newer(image).map(|newer| newer.to_string());
    let tried = Attempt::of(cube.name()).image;
    let free = quarantine(cube)?.is_none();
    let mut result = Ok(());
    if care.versions == Versions::Install && free && newer.is_some() && newer != tried {
        result = install(cube).map(|_| ());
        if result.is_ok() {
            // Perhaps that solves everything else.
            return result;
        }
    }
    if let Some(text) = seen.summary(care.severity) {
        react(cube, care.weakness, "the check of its image", &text)?;
    }
    result
}

/// Cuts a Cube off, if that was decided and it is not cut off that far already.
pub fn react(cube: &Cube, reaction: Reaction, by: &str, text: &str) -> Result<(), Failure> {
    let Some(measure) = reaction.measure() else {
        return Ok(());
    };
    if quarantine(cube)?.is_some_and(|present| present.measure >= measure) {
        return Ok(());
    }
    let result = confine(cube, measure, by, text);
    record("confine-cube", cube.name(), &result);
    result.map(|_| ())
}

/// Fetches, accepts and installs the newer version of the image of a Cube.
fn install(cube: &Cube) -> Result<String, Failure> {
    let result = try_to_install(cube);
    let attempt = Attempt {
        image: Attempt::of(cube.name()).image,
        at: now(),
        failure: result.as_ref().err().map(ToString::to_string),
    };
    attempt.save(cube.name())?;
    record("install-newest", cube.name(), &result);
    result
}

fn try_to_install(cube: &Cube) -> Result<String, Failure> {
    let (_, reference) = expect_newer(cube)?;
    JOB.note(&json!({ "detail": format!("fetching {reference} for {}", cube.name()) }))?;
    let account = Care::of(cube.name())?.login()?;
    let image = fetch::obtain(&JOB, &reference, account)?;
    library::accept(&image.to_string())?;
    let mut text: Value = serde_json::from_str(&manifest(cube)?)
        .or_fail(ErrorCode::UnknownOutcome, "manifest of the Cube")?;
    text["image"] = image.to_string().into();
    let text = serde_json::to_vec_pretty(&text).or_fail(ErrorCode::Invalid, "manifest")?;
    let manifest = Manifest::parse(&text)?;
    // If it does not start, it would not do so tomorrow either.
    let attempt = Attempt {
        image: Some(image.to_string()),
        at: now(),
        failure: Some("it was interrupted".to_owned()),
    };
    attempt.save(cube.name())?;
    JOB.note(&json!({ "detail": format!("installing it for {}", cube.name()) }))?;
    order_update(cube, &manifest, &library::folder(&image), &trust()?)
}

/// The present image of a Cube that has a newer version, and its name.
pub fn expect_newer(cube: &Cube) -> Result<(Digest, Reference), Failure> {
    let image = image(cube)?;
    let seen = Seen::of(&image)?.ok_or_else(no_newer)?;
    seen.newer(&image).ok_or_else(no_newer)?;
    let reference = reference(&seen.source).ok_or_else(no_newer)?;
    Ok((image, reference))
}

/// Nobody has ordered this, but it must be possible to find out about it.
pub fn record(action: &str, cube: &Id, result: &Result<String, Failure>) {
    let (step, detail) = match result {
        Ok(text) => (Step::Done, text.clone()),
        Err(failure) => (Step::Failed, failure.to_string()),
    };
    let _ = Writer.record(Entry {
        actor: "server".to_owned(),
        action: action.to_owned(),
        target: format!("cube {cube}"),
        order: String::new(),
        step,
        detail,
    });
}
