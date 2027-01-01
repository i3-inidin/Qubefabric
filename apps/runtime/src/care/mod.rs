//! Care for Cubes that run: known weaknesses, newer versions, strange behavior.

mod behavior;
mod seen;
mod settings;
mod work;

use std::collections::BTreeMap;
use std::thread::sleep;
use std::time::Duration;

use qf_crypto::digest;
use qf_runtime::Cube;
use qf_types::{Failure, Id, OrFail, date, now};
use serde_json::{Value, json};

use crate::backup::today_at;
use crate::job::Job;
use crate::{cube, input, unknown};
use behavior::Notices;
use seen::{Attempt, Seen, image, no_newer};
use settings::{Care, Plan, Versions};
use work::{Last, expect_newer};

pub use behavior::keep as watch_behavior;
pub use settings::{load, save};
pub use work::work;

const JOB: Job = Job {
    name: "care",
    what: "a check of the images",
};
const INTERVAL: Duration = Duration::from_secs(20);
/// After a failure the next attempt follows in so many seconds.
const AGAIN: u64 = 60 * 60;
/// Without a check for so long, somebody should know. In seconds.
const OLD: u64 = 3 * 24 * 60 * 60;

/// The time of day at which everything is checked, if it is.
pub fn daily() -> Result<Option<String>, Failure> {
    Ok(Plan::load()?.time)
}

/// Names the state an order depends on.
pub fn base(words: &[&str]) -> Result<String, Failure> {
    let hash = |value: Value| digest(value.to_string().as_bytes()).to_string();
    match words {
        ["care-set", name] => Ok(hash(json!(Care::of(cube(name)?.name())?))),
        ["care-plan", _] => Ok(hash(json!(Plan::load()?))),
        ["care-now"] => Ok("check".to_owned()),
        ["care-install", name] => {
            let cube = cube(name)?;
            let image = image(&cube)?;
            let newest = Seen::of(&image)?.and_then(|seen| seen.newest);
            let newest = newest.unwrap_or_default();
            Ok(format!("{} {newest}", qf_runtime::revision(&cube)?))
        }
        ["care-known", name] => {
            let cube = cube(name)?;
            let seen = Seen::of(&image(&cube)?)?;
            let notices = Notices::of(cube.name())?;
            Ok(hash(json!([seen.map(|seen| seen.found), notices])))
        }
        _ => Err(unknown()),
    }
}

/// Says what an order would do.
pub fn check(words: &[&str]) -> Result<String, Failure> {
    match words {
        ["care-set", name] => {
            let cube = cube(name)?;
            let care = Care::with(&cube, &input()?)?;
            let warning = if care.versions == Versions::Install {
                "\nNote      whoever controls this name at the registry decides what runs here. \
                 With\n          a name like latest, that can be a completely different version"
            } else {
                ""
            };
            Ok(format!("Cube      {name}\n{care}{warning}"))
        }
        ["care-plan", time] => Ok(match Plan::parse(time)?.time {
            Some(time) => format!(
                "Check     the images of all Cubes, every day at {time}\n\
                 Asks      osv.dev for known weaknesses. It gets names and versions of packages.\n\
                 \u{20}         And the registries of the images for newer versions"
            ),
            None => "End       the daily check of the images\n\
                     Effect    nobody hears of new weaknesses or versions any more"
                .to_owned(),
        }),
        ["care-now"] => Ok("Check     the images of all Cubes, now\n\
             Asks      osv.dev for known weaknesses, and the registries for newer versions\n\
             Effect    whatever was decided for each Cube, if something is found"
            .to_owned()),
        ["care-install", name] => {
            let cube = cube(name)?;
            let (image, reference) = expect_newer(&cube)?;
            let newer = Seen::of(&image)?.and_then(|seen| seen.newer(&image));
            let newer = newer.ok_or_else(no_newer)?;
            Ok(format!(
                "Update    cube {name} to what {reference} contains now\n\
                 Image     {newer}\n\
                 So far    {image}\n\
                 Steps     it is fetched, looked through and accepted with the key of this server.\n\
                 \u{20}         Then it replaces the present version like with every update: as soon as\n\
                 \u{20}         nobody is connected, and in the maintenance window if there is one\n\
                 Return    to the present version if it does not start. Later: qf cube back {name}"
            ))
        }
        ["care-known", name] => {
            let cube = cube(name)?;
            let (weaknesses, notices) = open(&cube)?;
            Ok(format!(
                "Cube      {name}\n\
                 Known     {weaknesses} weaknesses, {notices} notices about its behavior\n\
                 Effect    there is no alert about them any more, and nothing else happens"
            ))
        }
        _ => Err(unknown()),
    }
}

/// Everything that nobody knows about yet.
fn open(cube: &Cube) -> Result<(usize, usize), Failure> {
    let seen = image(cube).and_then(|image| Seen::of(&image))?;
    let weaknesses = seen.map_or(0, |seen| seen.found.iter().filter(|one| !one.noted).count());
    Ok((weaknesses, Notices::of(cube.name())?.open.len()))
}

/// Carries an order out.
pub fn run(words: &[&str]) -> Result<String, Failure> {
    match words {
        ["care-set", name] => {
            let cube = cube(name)?;
            Care::with(&cube, &input()?)?.save(cube.name())?;
            Ok(format!("the care for cube {name} is as decided"))
        }
        ["care-plan", time] => {
            let plan = Plan::parse(time)?;
            plan.save()?;
            Ok(match plan.time {
                Some(time) => format!("the images are checked every day at {time}"),
                None => "the images are not checked any more".to_owned(),
            })
        }
        ["care-now"] => {
            JOB.begin(&["care-work"], &[])?;
            Ok("the images are being checked".to_owned())
        }
        ["care-install", name] => {
            expect_newer(&cube(name)?)?;
            JOB.begin(&["care-work", "install", name], &[])?;
            Ok(format!("the newer version of cube {name} is being fetched"))
        }
        ["care-known", name] => {
            note(&cube(name)?)?;
            Ok(format!("everything about cube {name} is known"))
        }
        ["care", name] => describe(&cube(name)?),
        ["care", name, "data"] => details(&cube(name)?),
        _ => Err(unknown()),
    }
}

/// Somebody knows about everything that was found. Whoever releases a Cube does,
/// or it would be cut off again at once.
pub fn note(cube: &Cube) -> Result<(), Failure> {
    Notices::note(cube.name())?;
    seen::note(cube).map(|_| ())
}

/// The Cube is gone.
pub fn forget(cube: &Id) {
    settings::forget(cube);
    Attempt::forget(cube);
    Notices::forget(cube);
}

/// Begins a check whenever it is time, for ever.
pub fn keep() {
    loop {
        if !JOB.is_running() && is_due().unwrap_or(false) {
            // Noted there if it fails.
            let _ = JOB.begin(&["care-work"], &[]);
        }
        sleep(INTERVAL);
    }
}

fn is_due() -> Result<bool, Failure> {
    let plan = Plan::load()?;
    let Some(time) = plan.time else {
        return Ok(false);
    };
    let last = Last::load();
    let since = last.succeeded.unwrap_or(last.begun);
    // A server without a way to the registries does not ask the whole day.
    let few = now().saturating_sub(since) < 4 * AGAIN;
    if last.failure.is_some() && few && now() > last.begun + AGAIN {
        return Ok(true);
    }
    let moment = today_at(&time)?;
    Ok(moment <= now() && last.begun.max(plan.since) < moment)
}

/// What somebody should hear of, with a name for each.
pub fn concerns() -> BTreeMap<String, String> {
    let mut all = BTreeMap::new();
    for cube in Cube::all().unwrap_or_default() {
        let name = cube.name();
        let Ok(care) = Care::of(name) else { continue };
        if let Ok(notices) = Notices::of(name)
            && let Some(latest) = notices.open.last()
        {
            all.insert(
                format!("behavior {name}"),
                format!("Cube {name}: {}", latest.sign.text),
            );
        }
        let Some((image, seen)) = found(&cube) else {
            continue;
        };
        if care.weakness != settings::Reaction::Off
            && let Some(text) = seen.summary(care.severity)
        {
            all.insert(format!("weakness {name}"), format!("Cube {name}: {text}"));
        }
        let attempt = Attempt::of(name);
        if let (Some(failure), Versions::Install) = (attempt.failure, care.versions) {
            let text = format!("Cube {name}: the newer version was not installed: {failure}");
            all.insert(format!("version {name}"), text);
        } else if care.versions == Versions::Tell && seen.newer(&image).is_some() {
            let text = format!("Cube {name}: there is a newer version of {}", seen.source);
            all.insert(format!("version {name}"), text);
        }
    }
    let last = Last::load();
    if let (Ok(Plan { time: Some(_), .. }), Some(failure)) = (Plan::load(), &last.failure)
        && let Some(succeeded) = last.succeeded
        && now().saturating_sub(succeeded) > OLD
    {
        let since = date(succeeded);
        let text = format!("The images could not be checked since {since} UTC: {failure}");
        all.insert("care".to_owned(), text);
    }
    all
}

/// What is known about the image of a Cube that is supposed to run.
fn found(cube: &Cube) -> Option<(qf_types::Digest, Seen)> {
    let image = cube.is_wanted().then(|| image(cube).ok()).flatten()?;
    Some((image, Seen::of(&image).ok()??))
}

/// About the whole server, for the overview.
pub fn overview() -> Result<Value, Failure> {
    let last = Last::load();
    let running = JOB.is_running();
    let detail = JOB.read::<Value>().map(|state| state["detail"].clone());
    Ok(json!({
        "time": Plan::load()?.time,
        "running": running,
        "detail": detail.filter(|_| running),
        "latest": (last.begun > 0).then_some(last.begun),
        "succeeded": last.succeeded,
        "failure": last.failure.filter(|_| !running),
    }))
}

/// About one Cube, for the overview.
pub fn about(cube: &Cube) -> Result<Value, Failure> {
    let care = Care::of(cube.name())?;
    let notices = Notices::of(cube.name())?;
    let image = image(cube).ok();
    let seen = match &image {
        Some(image) => Seen::of(image)?,
        None => None,
    };
    let count = |least: u8, below: u8| {
        let found = seen.iter().flat_map(|seen| &seen.found);
        let scores = found.filter_map(|one| one.score);
        scores
            .filter(|score| (least..below).contains(score))
            .count()
    };
    let newer = seen.as_ref().zip(image.as_ref());
    let attempt = Attempt::of(cube.name());
    Ok(json!({
        "care": care,
        "notices": notices.open,
        "checked": seen.as_ref().and_then(|seen| seen.checked),
        "failure": seen.as_ref().and_then(|seen| seen.failure.clone()),
        "unclear": seen.as_ref().and_then(|seen| seen.unclear.clone()),
        "trouble": seen.as_ref().and_then(|seen| seen.trouble.clone()),
        "source": seen.as_ref().map(|seen| seen.source.clone()),
        "critical": count(90, 101),
        "high": count(70, 90),
        "all": seen.as_ref().map_or(0, |seen| seen.found.len()),
        "open": seen.as_ref().and_then(|seen| seen.summary(care.severity)),
        "followed": seen.as_ref().is_some_and(|seen| seen.newest.is_some()),
        "newer": newer.and_then(|(seen, image)| seen.newer(image)).map(|one| one.to_string()),
        "attempt": (attempt.at > 0).then_some(attempt),
    }))
}

/// Every weakness, as data.
fn details(cube: &Cube) -> Result<String, Failure> {
    let seen = Seen::of(&image(cube)?)?.unwrap_or_default();
    serde_json::to_string(&seen.found).or_fail(qf_types::ErrorCode::Invalid, "weaknesses")
}

/// Everything for people.
fn describe(cube: &Cube) -> Result<String, Failure> {
    let name = cube.name();
    let mut lines = vec![format!("Cube      {name}\n{}", Care::of(name)?)];
    for notice in Notices::of(name)?.open {
        lines.push(format!(
            "NOTICED   {} UTC: {}",
            date(notice.since),
            notice.sign.text
        ));
    }
    let image = image(cube)?;
    let Some(seen) = Seen::of(&image)? else {
        lines.push("Checked   not yet. To do that now: qf image check".to_owned());
        return Ok(lines.join("\n"));
    };
    lines.push(format!("Image     {}", seen.source));
    if seen.newer(&image).is_some() {
        lines.push(format!(
            "Newer     there is a newer version: qf cube newest {name}"
        ));
    }
    let checked = seen
        .checked
        .map_or_else(|| "not yet".to_owned(), |at| date(at) + " UTC");
    let result = seen.unclear.map_or_else(
        || format!("{} known weaknesses", seen.found.len()),
        |reason| format!("weaknesses unknown: {reason}"),
    );
    lines.push(format!("Checked   {checked}, {result}"));
    lines.extend(seen.failure.map(|text| format!("Problem   {text}")));
    lines.extend(seen.trouble.map(|text| format!("Problem   {text}")));
    for one in seen
        .found
        .iter()
        .filter(|one| !one.noted || one.score >= Some(70))
    {
        let score = one.score.map_or_else(
            || " ?  ".to_owned(),
            |score| format!("{:>2}.{}", score / 10, score % 10),
        );
        let new = if one.noted { "   " } else { "NEW" };
        let fixed = one.fixed.as_ref().map_or_else(
            || "no version without it".to_owned(),
            |version| format!("solved in {version}"),
        );
        lines.push(format!(
            "  {new} {score} {} in {} {}, {fixed}",
            one.id, one.component, one.version
        ));
    }
    Ok(lines.join("\n"))
}
