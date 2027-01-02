//! Newer versions of Qubefabric itself and of the packages of the system.

mod follow;
mod packages;
mod plan;
mod source;

use std::collections::BTreeMap;
use std::thread::sleep;
use std::time::Duration;

use qf_audit::{Entry, Journal, Step, Writer};
use qf_crypto::digest;
use qf_types::{ErrorCode, Failure, date, now};
use serde_json::{Value, json};

use crate::backup::today_at;
use crate::care::daily;
use crate::job::Job;
use crate::unknown;
use follow::{Progress, State};
pub use follow::{answer, program};
use packages::needs_restart;
pub use packages::provide;
use plan::{Choice, Found, Plan};
use source::{COMMIT, Newer, Origin, previous};

const JOB: Job = Job {
    name: "system",
    what: "work on the software of this server",
};
const INTERVAL: Duration = Duration::from_secs(60);
/// More than so many packages are only counted.
const SHOWN: usize = 12;

fn short(commit: &str) -> &str {
    commit.get(..10).unwrap_or(commit)
}

/// Whether this is about the software of the server.
pub fn knows(words: &[&str]) -> bool {
    words
        .first()
        .is_some_and(|word| word.starts_with("system-"))
}

/// Changes with everything that an order depends on.
pub fn base(words: &[&str]) -> Result<String, Failure> {
    let hash = |value: Value| digest(value.to_string().as_bytes()).to_string();
    match words {
        ["system-plan", ..] => Ok(hash(json!(Plan::load()?))),
        ["system-packages"] => Ok(hash(json!(Found::load().packages))),
        ["system-back"] => Ok(previous().unwrap_or_default()),
        ["system-renew", _] => Ok(COMMIT.unwrap_or_default().to_owned()),
        ["system-look" | "system-cancel"] => Ok("software".to_owned()),
        _ => Err(unknown()),
    }
}

/// Says what an order would do.
pub fn check(words: &[&str]) -> Result<String, Failure> {
    match words {
        ["system-look"] => Ok(
            "Look for  newer versions of Qubefabric and of the packages of the \
             system\n\
             Asks      the repository of Qubefabric and the package sources of this server\n\
             Effect    nothing is installed"
                .to_owned(),
        ),
        ["system-plan", qubefabric, packages] => {
            let plan = Plan::parse(qubefabric, packages)?;
            let words = |choice| match choice {
                Choice::Off => "nobody asks for newer versions",
                Choice::Show => "newer versions are shown, a person installs them",
                Choice::Tell => "there is an alert, a person installs them",
                Choice::Install => "installed by themselves",
            };
            let note = match plan.packages {
                Choice::Install => {
                    "\nNote      a new kernel only works after a restart. That stays your decision"
                }
                _ => "",
            };
            Ok(format!(
                "Daily     {}\n\
                 Qubefabric {}\n\
                 Packages  {}{note}",
                daily()?.map_or_else(
                    || "never, because the daily check is off. To change that: qf image check \
                        --daily <time>"
                        .to_owned(),
                    |time| format!("at {time}, together with the check of the images")
                ),
                words(plan.qubefabric),
                words(plan.packages)
            ))
        }
        ["system-renew", commit] => preview_renew(&expect_newer(commit)?),
        ["system-back"] => {
            let before = expect_previous()?;
            Ok(format!(
                "Return    Qubefabric to its version before, {before}\n{EXCHANGE}\n\
                 Refused   if that version could not read what is stored now"
            ))
        }
        ["system-packages"] => preview_packages(&Found::load()),
        ["system-cancel"] => {
            JOB.expect_running()?;
            Ok("End       what is under way\n\
                Effect    only as long as nothing is being installed. Nothing is changed then"
                .to_owned())
        }
        _ => Err(unknown()),
    }
}

const EXCHANGE: &str = "\
Cubes     keep running, and so do connections between them and with the internet
Pause     for a few seconds nobody can sign in, and no new connection may be opened.
\u{20}         Everybody has to sign in again after that
If not    if a service does not work afterwards, everything returns to the present
\u{20}         version by itself";

fn expect_newer(commit: &str) -> Result<Newer, Failure> {
    let named = |newer: &Newer| commit.len() >= 7 && newer.commit.starts_with(commit);
    let newer = Found::load().newer.filter(named);
    newer.ok_or_else(|| {
        let text = "this version was not found by the latest look. Look once more";
        Failure::new(ErrorCode::Conflict, text)
    })
}

fn expect_previous() -> Result<String, Failure> {
    previous().ok_or_else(|| {
        let text = "there is no earlier version on this server";
        Failure::new(ErrorCode::Invalid, text)
    })
}

fn preview_renew(newer: &Newer) -> Result<String, Failure> {
    let origin = Origin::expect()?;
    let mut lines = vec![format!(
        "Update    Qubefabric from {} to {} of {}, branch {}",
        COMMIT.map_or("an unknown version", short),
        short(&newer.commit),
        newer.date,
        origin.branch
    )];
    for change in newer.changes.iter().take(SHOWN) {
        lines.push(format!("New       {change}"));
    }
    if newer.changes.len() > SHOWN {
        let more = newer.changes.len() - SHOWN;
        lines.push(format!("          and {more} more"));
    }
    lines.push(
        "Steps     the source code is fetched and built on this server, which takes some\n\
         \u{20}         minutes and about 1 GB of memory. Then the programs are exchanged"
            .to_owned(),
    );
    lines.push(EXCHANGE.to_owned());
    Ok(lines.join("\n"))
}

fn preview_packages(found: &Found) -> Result<String, Failure> {
    if found.packages.is_empty() {
        let text = "no newer package is known. Look once more";
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    let mut lines = vec![format!(
        "Install   {} packages of the system, {} of them solve security problems",
        found.packages.len(),
        found.security()
    )];
    for one in found.packages.iter().take(SHOWN) {
        let from = one.from.as_deref().unwrap_or("nothing");
        let security = if one.security { ", security" } else { "" };
        lines.push(format!(
            "Package   {} from {from} to {}{security}",
            one.name, one.to
        ));
    }
    if found.packages.len() > SHOWN {
        lines.push(format!(
            "          and {} more",
            found.packages.len() - SHOWN
        ));
    }
    lines.push(
        "Effect    services of the system that use them are restarted. Cubes keep running\n\
         Settings  that somebody has changed stay as they are\n\
         Return    is not possible. A new kernel only works after a restart"
            .to_owned(),
    );
    Ok(lines.join("\n"))
}

/// Carries an order out.
pub fn run(words: &[&str]) -> Result<String, Failure> {
    match words {
        ["system-look"] => {
            JOB.begin(&["system-work", "look"], &[])?;
            Ok("newer versions are being looked for".to_owned())
        }
        ["system-plan", qubefabric, packages] => {
            Plan::parse(qubefabric, packages)?.save()?;
            Ok("newer versions are treated as decided".to_owned())
        }
        ["system-renew", commit] => {
            let newer = expect_newer(commit)?;
            Origin::expect()?;
            JOB.begin(&["system-work", "renew", &newer.commit], &[])?;
            Ok("Qubefabric is being updated".to_owned())
        }
        ["system-back"] => {
            expect_previous()?;
            JOB.begin(&["system-work", "back"], &[])?;
            Ok("Qubefabric returns to the version before".to_owned())
        }
        ["system-packages"] => {
            JOB.begin(&["system-work", "packages"], &[])?;
            Ok("the packages are being installed".to_owned())
        }
        ["system-cancel"] => {
            JOB.cancel()?;
            Ok("it ends soon".to_owned())
        }
        _ => Err(unknown()),
    }
}

/// Does the work these words name.
pub fn work(words: &[&str]) -> Result<(), Failure> {
    let _lock = JOB.enter()?;
    let (action, about) = match words {
        [_, "renew", commit] => (
            "update-qubefabric",
            format!("the update of Qubefabric to {}", short(commit)),
        ),
        [_, "back"] => (
            "return-qubefabric",
            "the return to the version before".to_owned(),
        ),
        [_, "packages"] => ("install-packages", "the newer packages".to_owned()),
        _ => ("look", "the search for newer versions".to_owned()),
    };
    let mut progress = Progress::new(about)?;
    JOB.started()?;
    let result = match words {
        [_, "renew", commit] => {
            Origin::expect().and_then(|origin| origin.renew(commit, &mut progress))
        }
        [_, "back"] => source::back(&mut progress),
        [_, "packages"] => install_packages(&mut progress),
        [_, "daily"] => look(&mut progress, Plan::load()?),
        _ => {
            let all = Choice::Show;
            let plan = Plan {
                qubefabric: all,
                packages: all,
            };
            look(&mut progress, plan)
        }
    };
    let mut state = progress.state;
    state.ended = Some(now());
    match &result {
        Ok(()) => "done".clone_into(&mut state.detail),
        Err(failure) => state.failure = Some(failure.to_string()),
    }
    if action != "look" {
        record(action, &result);
    }
    JOB.note(&state)
}

fn install_packages(progress: &mut Progress) -> Result<(), Failure> {
    progress.say("installing the packages")?;
    packages::install(progress)?;
    let mut found = Found::load();
    found.packages = packages::newer()?;
    found.save()
}

/// Looks for everything that is wanted, and installs it if that was decided.
fn look(progress: &mut Progress, plan: Plan) -> Result<(), Failure> {
    let mut found = Found::load();
    let mut problems = Vec::new();
    found.looked = now();
    found.save()?;
    if plan.qubefabric != Choice::Off
        && let Some(origin) = Origin::load()?
    {
        progress.say("asking for a newer version of Qubefabric")?;
        match origin.look() {
            Ok(newer) => found.newer = newer,
            Err(failure) => problems.push(failure.to_string()),
        }
    }
    JOB.go_on()?;
    if plan.packages != Choice::Off {
        progress.say("asking for newer packages")?;
        match packages::refresh().and_then(|()| packages::newer()) {
            Ok(newer) => found.packages = newer,
            Err(failure) => problems.push(failure.to_string()),
        }
    }
    let wanted = plan.packages == Choice::Install && !found.packages.is_empty();
    found.failure = (!problems.is_empty()).then(|| problems.join("\n"));
    found.save()?;
    if wanted {
        let result = install_packages(progress);
        record("install-packages", &result);
        result?;
    }
    match found.failure {
        None => Ok(()),
        Some(text) => Err(Failure::new(ErrorCode::Unavailable, text)),
    }
}

fn record(action: &str, result: &Result<(), Failure>) {
    let (step, detail) = match result {
        Ok(()) => (Step::Done, String::new()),
        Err(failure) => (Step::Failed, failure.to_string()),
    };
    let _ = Writer.record(Entry {
        actor: "server".to_owned(),
        action: action.to_owned(),
        target: "server".to_owned(),
        order: String::new(),
        step,
        detail,
    });
}

/// Looks once a day, for ever.
pub fn keep() {
    loop {
        if !JOB.is_running() && is_due().unwrap_or(false) {
            // Shown as the latest work if it fails.
            let _ = JOB.begin(&["system-work", "daily"], &[]);
        }
        sleep(INTERVAL);
    }
}

fn is_due() -> Result<bool, Failure> {
    let plan = Plan::load()?;
    if plan.qubefabric == Choice::Off && plan.packages == Choice::Off {
        return Ok(false);
    }
    let Some(time) = daily()? else {
        return Ok(false);
    };
    let moment = today_at(&time)?;
    Ok(moment <= now() && Found::load().looked < moment)
}

/// What somebody should hear of, with a name for each.
pub fn concerns() -> BTreeMap<String, String> {
    let mut all = BTreeMap::new();
    let Ok(plan) = Plan::load() else { return all };
    let found = Found::load();
    if plan.qubefabric == Choice::Tell
        && let Some(newer) = &found.newer
    {
        let text = format!("There is a newer version of Qubefabric of {}", newer.date);
        all.insert("newer qubefabric".to_owned(), text);
    }
    if matches!(plan.packages, Choice::Tell | Choice::Install) {
        if !found.packages.is_empty() {
            let (count, security) = (found.packages.len(), found.security());
            let text = format!("{count} newer packages wait, {security} of them for security");
            all.insert("newer packages".to_owned(), text);
        }
        if needs_restart() {
            let text = "The server needs a restart, so that what was installed is used";
            all.insert("restart".to_owned(), text.to_owned());
        }
    }
    all
}

/// As data, for the overview.
pub fn overview() -> Result<Value, Failure> {
    let found = Found::load();
    let mut latest = json!(JOB.read::<State>());
    if !latest.is_null() {
        latest["running"] = JOB.is_running().into();
    }
    Ok(json!({
        "commit": COMMIT,
        "branch": Origin::load()?.map(|origin| origin.branch),
        "before": previous(),
        "plan": Plan::load()?,
        "looked": (found.looked > 0).then_some(found.looked),
        "failure": found.failure,
        "newer": found.newer,
        "packages": found.packages,
        "restart": needs_restart(),
        "latest": latest,
    }))
}

/// For people.
pub fn describe() -> Vec<String> {
    let found = Found::load();
    let mut lines = vec![format!(
        "Version   {}",
        COMMIT.map_or("built by hand", short)
    )];
    if let Some(newer) = &found.newer {
        let name = short(&newer.commit);
        lines.push(format!(
            "Newer     {name} of {}, to install it: qf server update {name}",
            newer.date
        ));
    }
    if !found.packages.is_empty() {
        let (count, security) = (found.packages.len(), found.security());
        lines.push(format!(
            "Packages  {count} newer ones, {security} for security, to install them: qf server \
             packages"
        ));
    }
    if needs_restart() {
        let text = "Restart   needed to use what was installed: qf server restart";
        lines.push(text.to_owned());
    }
    if let Some(state) = JOB.read::<State>() {
        let end = match (&state.failure, state.ended) {
            _ if JOB.is_running() => state.detail,
            (Some(failure), _) => format!("failed: {failure}"),
            (None, Some(ended)) => format!("done on {} UTC", date(ended)),
            (None, None) => "interrupted".to_owned(),
        };
        lines.push(format!("Software  {}: {end}", state.about));
    }
    lines
}
