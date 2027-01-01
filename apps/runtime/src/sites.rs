//! Websites of this server.

use std::collections::BTreeMap;
use std::fs::{self, DirBuilder, File};
use std::io::ErrorKind;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

use qf_backup::Pair;
use qf_capability::Site;
use qf_quorum::{Change, State, change, read};
use qf_runtime::{Cube, State as CubeState, status, write_settings};
use qf_service::{RUN, store};
use qf_types::{ErrorCode, Failure, Id, OrFail};

use crate::envoy::{Ready, files};
use crate::ports;
use crate::proof::{Proof, days_left, file, folder, lifetime, load, open};
use crate::tell::{tell, unknown_cube};
use crate::{address, certificates, manner};

/// From here on, everybody who looks at the server is told that a certificate
/// expires soon.
const SOON: i64 = 14;

/// If another website shows the same pages.
const LINGERING: &str = "visitors who are connected already may continue for up to ten minutes";
/// Why a website does not work until its first certificate was fetched.
const WAITING: &str = "its certificate is still being fetched";

/// Only one process at a time changes certificates and settings.
pub fn alone() -> Result<File, Failure> {
    let what = "cannot change the websites";
    let created = DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(folder());
    let lock = created.and_then(|()| File::create(folder().join("lock")));
    let lock = lock.or_fail(ErrorCode::Unavailable, what)?;
    lock.lock().or_fail(ErrorCode::Unavailable, what)?;
    Ok(lock)
}

/// Everything that needs a certificate: the websites, and the web interface.
pub fn names(state: &State) -> Vec<&str> {
    let mut names: Vec<&str> = state.sites.iter().map(|site| &*site.name).collect();
    let address = state.address.as_deref();
    names.extend(address.filter(|name| !names.contains(name)));
    names
}

fn is_needed(state: &State, name: &str) -> bool {
    names(state).contains(&name)
}

pub fn find<'a>(state: &'a State, name: &str) -> Result<&'a Site, Failure> {
    state
        .sites
        .iter()
        .find(|site| site.name == name)
        .ok_or_else(|| {
            let text = format!("there is no website {name}");
            Failure::new(ErrorCode::Invalid, text)
        })
}

/// Says what a new website means.
pub fn preview_add(site: &Site, proof: &Proof) -> Result<String, Failure> {
    let state = read()?;
    if let Ok(other) = find(&state, &site.name) {
        let text = format!("there is {other} already");
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    let mut effect = "";
    if state.sites.is_empty() {
        for entry in Site::entries() {
            if let Some(other) = state.entries.iter().find(|other| other.port == entry.port) {
                let text = format!("websites need this port, already in use: {other}");
                return Err(Failure::new(ErrorCode::Conflict, text));
            }
            ports::is_free(entry.port)?;
        }
        effect = "\nEffect    the ports 80 and 443 of this server are opened. The first one only\n\
                  \u{20}         sends visitors on to the second one";
    }
    let Site {
        name, cube, port, ..
    } = site;
    let missing = if qf_runtime::revision(&ingress())? == "never started" {
        "\nNeeded    a Cube with the name ingress, which receives the visitors. It has\n\
         \u{20}         never been started here, see: docs/internet.md"
    } else {
        ""
    };
    let renewal = if proof.automatic {
        ""
    } else {
        ", a new certificate in time"
    };
    Ok(format!(
        "Publish   https://{name} for everybody who can reach this server\n\
         Pages     come from {cube}:{port}\n\
         Proof     certificate {}{effect}\n\
         Encrypted with TLS 1.3 up to the Cube ingress, and again from there to {cube}.\n\
         \u{20}         Its program sees everything in between\n\
         Yours     that the name leads to this server{renewal}, and\n\
         \u{20}         the firewalls on and in front of this server{missing}{}",
        proof.describe()?,
        unknown_cube(cube)?
    ))
}

/// Says what another certificate means.
pub fn preview_certificate(name: &str, proof: &Proof) -> Result<String, Failure> {
    let state = read()?;
    let site = find(&state, name)?;
    Ok(format!(
        "Replace   the certificate of {site}\n\
         Before    {}\n\
         From now  {}\n\
         Effect    new visitors get the new one. Who is connected keeps the former one\n\
         \u{20}         for up to ten minutes. What takes longer then has to connect again",
        load(name)
            .and_then(|stored| lifetime(&stored.certificate))
            .unwrap_or_else(|_| "none that works".to_owned()),
        proof.describe()?
    ))
}

/// Says what the end of a website means.
pub fn preview_remove(name: &str) -> Result<String, Failure> {
    let state = read()?;
    let site = find(&state, name)?;
    let ports = if state.sites.len() == 1 {
        "\n\u{20}         It is the last website, so the ports 80 and 443 are closed"
    } else {
        ""
    };
    Ok(format!(
        "Remove    {site}\n\
         Effect    nobody gets its pages any more{ports}\n\
         Deleted   its certificate and private key on this server\n\
         Remains   the Cube {} with its data",
        site.cube
    ))
}

/// Uses the certificate that this server has fetched itself.
pub fn renew(name: &str, proof: &Proof) -> Result<(), Failure> {
    let _lock = alone()?;
    let state = read()?;
    if !is_needed(&state, name) {
        let text = format!("nobody needs a certificate for {name} any more");
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    if !load(name)?.automatic {
        let text = "a person has given the website another certificate in the meantime";
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    proof.store(name)?;
    settle(&state);
    Ok(())
}

/// Whether somebody receives the visitors.
pub fn is_receiving() -> bool {
    status(&ingress()).is_ok_and(|report| matches!(report.state, CubeState::Running { .. }))
}

/// Writes the settings anew, for example because a proof has to be shown.
pub fn publish() -> Result<(), Failure> {
    let _lock = alone()?;
    settle(&read()?);
    Ok(())
}

/// Publishes a website.
pub fn add(site: &Site, proof: &Proof) -> Result<String, Failure> {
    let lock = alone()?;
    if find(&read()?, &site.name).is_ok() {
        let text = format!("there is a website {} already", site.name);
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    proof.store(&site.name)?;
    certificates::forget(&site.name);
    let state = match change(Change::AddSite(site.clone())) {
        Ok(state) => state,
        Err(failure) => {
            // Its private key must not stay without a website.
            if read().is_ok_and(|state| !is_needed(&state, &site.name)) {
                let _ = fs::remove_file(file(&site.name));
            }
            return Err(failure);
        }
    };
    // First the way to the pages, then the program that uses it, then visitors.
    let ingress = Id::ingress();
    let mut names = site.cubes();
    names.push(&ingress);
    let told = tell(&names);
    let left = settle(&state);
    drop(lock);
    let told = told.and(tell(&[&Id::internet()]));
    let fetching = if proof.automatic && proof.certificate.is_empty() {
        "\nNote      its certificate is being fetched, see: qf site list"
    } else {
        ""
    };
    let text = format!("published: {site}{fetching}{}", receiver());
    let ports = Site::entries().map(|entry| entry.port);
    told.permitted(&with(&text, &left), &ports)
}

/// Publishes a website from a backup, with everybody who got in.
pub fn bring_back(site: &Site, pair: &Pair) -> Result<String, Failure> {
    manner::admit(&site.name, &pair.visitors)?;
    add(site, &Proof::from_backup(pair))
}

/// Uses another certificate from now on.
pub fn replace(name: &str, proof: &Proof) -> Result<String, Failure> {
    let _lock = alone()?;
    let state = read()?;
    find(&state, name)?;
    proof.store(name)?;
    certificates::forget(name);
    let left = settle(&state);
    let text = if proof.automatic {
        format!("the certificate of https://{name} is being fetched, see: qf site list")
    } else {
        format!("https://{name} has a new certificate")
    };
    let text = format!("{text}{}", receiver());
    Ok(with(&text, &left))
}

/// Ends a website.
pub fn remove(name: &str) -> Result<String, Failure> {
    let lock = alone()?;
    let site = find(&read()?, name)?.clone();
    let state = change(Change::RemoveSite(name.to_owned()))?;
    manner::forget(name);
    let left = settle(&state);
    let deleted = if is_needed(&state, name) {
        // The web interface has the same name. From now on nobody else renews it.
        let kept = load(name).is_ok_and(|stored| stored.automatic);
        if !kept {
            Proof::to_be_fetched().store(name)?;
        }
        Ok(())
    } else {
        fs::remove_file(file(name))
    };
    drop(lock);
    let (internet, ingress) = (Id::internet(), Id::ingress());
    let mut names = site.cubes();
    names.extend([&internet, &ingress]);
    let told = tell(&names);
    let text = with(&format!("https://{name} is no longer published"), &left);
    let shared = |other: &Site| (&other.cube, other.port) == (&site.cube, site.port);
    let text = if state.sites.iter().any(shared) {
        // Their connections serve another website as well, so they stay.
        format!("{text}\nNote      {LINGERING}")
    } else {
        text
    };
    let text = match deleted {
        Err(error) if error.kind() != ErrorKind::NotFound => {
            format!("{text}\nWARNING: its private key is still on this server: {error}")
        }
        _ => text,
    };
    told.withdrawn(&text)
}

pub fn with(text: &str, left: &[String]) -> String {
    let lines = left.iter().map(|line| format!("\nWARNING: {line}"));
    format!("{text}{}", lines.collect::<String>())
}

fn ingress() -> Cube {
    Cube::new(Id::ingress())
}

/// A note if nobody would receive the visitors.
fn receiver() -> &'static str {
    if is_receiving() {
        return "";
    }
    "\nNote      the Cube ingress is not running. Without it nobody gets the pages"
}

/// Writes the settings anew before the Cube that receives visitors starts.
pub fn prepare(name: &Id) -> Result<(), Failure> {
    if *name != Id::ingress() {
        return Ok(());
    }
    let _lock = alone()?;
    for problem in settle(&read()?) {
        // The other websites work. This one is shown in the list.
        eprintln!("{problem}");
    }
    Ok(())
}

/// Writes the settings for all websites. A website without a usable certificate
/// is left out, so that the others keep working. Returns what went wrong.
pub fn settle(state: &State) -> Vec<String> {
    let (mut sites, mut left) = (Vec::new(), Vec::new());
    for site in &state.sites {
        match ready(site) {
            Ok(ready) => sites.push(ready),
            Err(failure) => left.push((site.name.as_str(), failure.to_string())),
        }
    }
    // For everybody who looks at the websites later.
    let names: BTreeMap<&str, &str> = left.iter().map(|(name, why)| (*name, &**why)).collect();
    if let Ok(data) = serde_json::to_vec(&names) {
        let _ = store(&left_out(), &data);
    }
    let mut problems: Vec<String> = left
        .iter()
        // That one is under way, and nothing is wrong yet.
        .filter(|(_, why)| *why != WAITING)
        .map(|(name, why)| {
            format!("{name} does not work: {why}. To try again, restart the Cube ingress")
        })
        .collect();
    let files = files(&state.sites, &sites, &certificates::shown());
    if let Err(failure) = write_settings(&Id::ingress(), &files) {
        problems.push(failure.to_string());
    }
    if let Err(failure) = address::hand_over(state) {
        problems.push(failure.to_string());
    }
    if let Err(error) = clean_up(state) {
        problems.push(format!(
            "a private key that is not needed any more is still there: {error}"
        ));
    }
    problems
}

/// Removes certificates of websites that do not exist any more.
fn clean_up(state: &State) -> std::io::Result<()> {
    let needed: Vec<PathBuf> = names(state).into_iter().map(file).collect();
    for entry in fs::read_dir(folder())? {
        let path = entry?.path();
        if path != folder().join("lock") && !needed.contains(&path) {
            fs::remove_file(path)?;
        }
    }
    Ok(())
}

/// Lists websites that had to be left out, and why. Written with the settings.
fn left_out() -> PathBuf {
    Path::new(RUN).join("websites-left-out")
}

fn ready(site: &Site) -> Result<Ready, Failure> {
    let pair = open(&site.name)?;
    if pair.certificate.is_empty() {
        return Err(Failure::new(ErrorCode::Unavailable, WAITING));
    }
    Ok(Ready {
        site: site.clone(),
        visitors: manner::visitors(&site.name)?,
        certificate: pair.certificate,
        key: pair.key,
    })
}

/// The certificates of all websites, for a backup. One that is damaged must not
/// prevent it.
pub fn pairs(state: &State) -> BTreeMap<String, Pair> {
    let pair = |site: &Site| {
        let mut pair = open(&site.name).ok()?;
        pair.visitors = manner::visitors(&site.name).ok()?;
        Some((site.name.clone(), pair))
    };
    state.sites.iter().filter_map(pair).collect()
}

/// Why a website does not work, if it had to be left out.
pub fn problem(name: &str) -> Option<String> {
    let mut left: BTreeMap<String, String> =
        serde_json::from_slice(&fs::read(left_out()).ok()?).ok()?;
    // That one is still on its way.
    left.remove(name).filter(|why| why != WAITING)
}

/// How long the certificate is still valid, for people.
pub fn validity(name: &str) -> String {
    if let Some(problem) = problem(name) {
        return format!("NOT WORKING: {problem}. To try again, restart the Cube ingress");
    }
    let automatic = load(name).is_ok_and(|stored| stored.automatic);
    let trouble = certificates::trouble(name).filter(|_| automatic);
    match (days_left(name), trouble) {
        (Err(_), Some(trouble)) => format!("NO CERTIFICATE YET: {trouble}"),
        (Err(_), None) if automatic => "its certificate is being fetched".to_owned(),
        (Ok(days @ 0..), Some(trouble)) => {
            format!("certificate valid for {days} more days. NOT RENEWED: {trouble}")
        }
        (Ok(_), Some(trouble)) => format!("CERTIFICATE EXPIRED: {trouble}"),
        (Ok(days @ 0..), None) if automatic => {
            format!("certificate valid for {days} more days, renewed in time")
        }
        (Ok(days @ 0..), None) => format!("certificate valid for {days} more days"),
        (Ok(_), None) => "CERTIFICATE EXPIRED".to_owned(),
        (Err(failure), None) => format!("NO CERTIFICATE: {failure}"),
    }
}

/// Lists all websites.
pub fn list() -> Result<String, Failure> {
    let state = read()?;
    if state.sites.is_empty() {
        return Ok("there are no websites".to_owned());
    }
    let lines = state.sites.iter();
    let lines: Vec<String> = lines
        .map(|site| format!("{site}  {}", validity(&site.name)))
        .collect();
    Ok(format!("{}{}", lines.join("\n"), receiver()))
}

/// What is wrong with websites and with the address of the web interface: the name
/// of each, and what a person has to know.
pub fn concerns(state: &State) -> Vec<(String, String)> {
    let names = names(state).into_iter().filter(|name| is_concern(name));
    names
        .map(|name| (name.to_owned(), validity(name)))
        .collect()
}

fn is_concern(name: &str) -> bool {
    if problem(name).is_some() {
        return true;
    }
    if load(name).is_ok_and(|stored| stored.automatic) {
        return certificates::trouble(name).is_some();
    }
    !days_left(name).is_ok_and(|days| days > SOON)
}

/// Warnings for everybody who looks at the server.
pub fn warnings(state: &State) -> Vec<String> {
    let concerns = concerns(state).into_iter();
    concerns
        .map(|(name, text)| {
            let advice = if find(state, &name).is_err() {
                format!("Web interface. Try again: qf address set {name}")
            } else if load(&name).is_ok_and(|stored| stored.automatic) {
                format!("Try again: qf site certificate {name} --automatic")
            } else {
                format!("Replace it: qf site certificate {name} --certificate <file> --key <file>")
            };
            format!("WARNING   {name}: {text}\n          {advice}")
        })
        .collect()
}
