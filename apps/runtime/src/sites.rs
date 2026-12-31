//! Websites of this server.

use std::collections::BTreeMap;
use std::fs::{self, DirBuilder, File};
use std::io::ErrorKind;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::Duration;

use qf_backup::Pair;
use qf_capability::Site;
use qf_crypto::{Certificate, digest};
use qf_quorum::{Change, State, change, read};
use qf_runtime::{Cube, State as CubeState, status, write_settings};
use qf_service::{DATA, RUN, store};
use qf_types::{ErrorCode, Failure, Id, OrFail, date};
use serde::{Deserialize, Serialize};

use crate::envoy::{Ready, files};
use crate::hidden::Hidden;
use crate::ports;
use crate::tell::{tell, unknown_cube};

/// From here on, everybody who looks at the server is told that a certificate
/// expires soon.
const SOON: i64 = 14;

/// If another website shows the same pages.
const LINGERING: &str = "visitors who are connected already may continue for up to ten minutes";
/// How often the security chip is asked again if it is busy.
const ATTEMPTS: u32 = 5;

/// A certificate with its private key, in PEM form, as it comes with an order.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Proof {
    certificate: String,
    key: String,
}

/// The same as it is stored.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Stored {
    certificate: String,
    key: Hidden,
}

impl Proof {
    /// Reads and checks it for the website with this name.
    pub fn parse(data: &[u8], name: &str) -> Result<Self, Failure> {
        let proof: Self =
            serde_json::from_slice(data).or_fail(ErrorCode::Invalid, "certificate")?;
        let certificate = Certificate::from_pem(proof.certificate.as_bytes())?;
        certificate.check_key(proof.key.as_bytes())?;
        if !certificate.covers(name) {
            let text = format!("the certificate is not made for {name}");
            return Err(Failure::new(ErrorCode::Invalid, text));
        }
        match certificate.days_left()? {
            Some(0..) => Ok(proof),
            Some(_) => Err(Failure::new(
                ErrorCode::Invalid,
                "the certificate has expired",
            )),
            None => Err(Failure::new(
                ErrorCode::Invalid,
                "the certificate is not valid yet",
            )),
        }
    }

    /// Takes one from a backup. It may have expired since then, which is better
    /// than none.
    pub fn from_backup(pair: &Pair) -> Self {
        Self {
            certificate: pair.certificate.clone(),
            key: pair.key.clone(),
        }
    }

    fn describe(&self) -> Result<String, Failure> {
        lifetime(&self.certificate)
    }

    fn store(&self, name: &str) -> Result<(), Failure> {
        let what = "cannot store the certificate";
        let stored = Stored {
            certificate: self.certificate.clone(),
            key: Hidden::new(self.key.as_bytes())?,
        };
        let data = serde_json::to_vec(&stored).or_fail(ErrorCode::Invalid, what)?;
        store(&file(name), &data).or_fail(ErrorCode::Unavailable, what)
    }
}

/// Names can be longer than a file name may be.
fn file(name: &str) -> PathBuf {
    let name = digest(name.as_bytes()).to_string();
    folder().join(name.trim_start_matches("sha256:"))
}

fn folder() -> PathBuf {
    Path::new(DATA).join("sites")
}

fn load(name: &str) -> Result<Stored, Failure> {
    let what = "cannot read the certificate";
    let data = fs::read(file(name)).or_fail(ErrorCode::Unavailable, what)?;
    serde_json::from_slice(&data).or_fail(ErrorCode::UnknownOutcome, what)
}

/// Only one process at a time changes certificates and settings.
fn alone() -> Result<File, Failure> {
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

fn find<'a>(state: &'a State, name: &str) -> Result<&'a Site, Failure> {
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
    let Site { name, cube, port } = site;
    let missing = if qf_runtime::revision(&ingress())? == "never started" {
        "\nNeeded    a Cube with the name ingress, which receives the visitors. It has\n\
         \u{20}         never been started here, see: docs/internet.md"
    } else {
        ""
    };
    Ok(format!(
        "Publish   https://{name} for everybody who can reach this server\n\
         Pages     come from {cube}:{port}\n\
         Proof     certificate {}{effect}\n\
         Encrypted with TLS 1.3 up to the Cube ingress, and again from there to {cube}.\n\
         \u{20}         Its program sees everything in between\n\
         Yours     that the name leads to this server, a new certificate in time, and\n\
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
            .unwrap_or_else(|failure| failure.to_string()),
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

/// Publishes a website.
pub fn add(site: &Site, proof: &Proof) -> Result<String, Failure> {
    let lock = alone()?;
    if find(&read()?, &site.name).is_ok() {
        let text = format!("there is a website {} already", site.name);
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    proof.store(&site.name)?;
    let state = match change(Change::AddSite(site.clone())) {
        Ok(state) => state,
        Err(failure) => {
            // Its private key must not stay without a website.
            if read().is_ok_and(|state| find(&state, &site.name).is_err()) {
                let _ = fs::remove_file(file(&site.name));
            }
            return Err(failure);
        }
    };
    // First the way to the pages, then the program that uses it, then visitors.
    let told = tell(&[&site.cube, &Id::ingress()]);
    let left = settle(&state);
    drop(lock);
    let told = told.and(tell(&[&Id::internet()]));
    let text = format!("published: {site}{}", receiver());
    let ports = Site::entries().map(|entry| entry.port);
    told.permitted(&with(&text, &left), &ports)
}

/// Uses another certificate from now on.
pub fn replace(name: &str, proof: &Proof) -> Result<String, Failure> {
    let _lock = alone()?;
    let state = read()?;
    find(&state, name)?;
    proof.store(name)?;
    let left = settle(&state);
    let text = format!("https://{name} has a new certificate{}", receiver());
    Ok(with(&text, &left))
}

/// Ends a website.
pub fn remove(name: &str) -> Result<String, Failure> {
    let lock = alone()?;
    let site = find(&read()?, name)?.clone();
    let state = change(Change::RemoveSite(name.to_owned()))?;
    let left = settle(&state);
    let deleted = fs::remove_file(file(name));
    drop(lock);
    let told = tell(&[&Id::internet(), &Id::ingress(), &site.cube]);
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

fn with(text: &str, left: &[String]) -> String {
    let lines = left.iter().map(|line| format!("\nWARNING: {line}"));
    format!("{text}{}", lines.collect::<String>())
}

fn ingress() -> Cube {
    Cube::new(Id::ingress())
}

/// A note if nobody would receive the visitors.
fn receiver() -> &'static str {
    match status(&ingress()).map(|report| report.state) {
        Ok(CubeState::Running { .. }) => "",
        _ => "\nNote      the Cube ingress is not running. Without it nobody gets the pages",
    }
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
fn settle(state: &State) -> Vec<String> {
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
        .map(|(name, why)| {
            format!("{name} does not work: {why}. To try again, restart the Cube ingress")
        })
        .collect();
    if let Err(failure) = write_settings(&Id::ingress(), &files(&sites)) {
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
    let needed: Vec<PathBuf> = state.sites.iter().map(|site| file(&site.name)).collect();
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
    let mut attempts = 0;
    let key = loop {
        attempts += 1;
        match load(&site.name)?.key.open() {
            Err(_) if attempts < ATTEMPTS => sleep(Duration::from_millis(300)),
            key => break key?,
        }
    };
    let stored = load(&site.name)?;
    let key = String::from_utf8(key);
    Ok(Ready {
        site: site.clone(),
        certificate: stored.certificate,
        key: key.or_fail(ErrorCode::Invalid, "private key")?,
    })
}

/// The certificates of all websites that work, for a backup.
pub fn pairs(state: &State) -> BTreeMap<String, Pair> {
    let pair = |site: &Site| {
        let Ready {
            certificate, key, ..
        } = ready(site).ok()?;
        Some((site.name.clone(), Pair { certificate, key }))
    };
    state.sites.iter().filter_map(pair).collect()
}

/// Why a website does not work, if it had to be left out.
pub fn problem(name: &str) -> Option<String> {
    let left: BTreeMap<String, String> =
        serde_json::from_slice(&fs::read(left_out()).ok()?).ok()?;
    left.get(name).cloned()
}

/// The certificate in a preview. It names no days that are left, because their
/// number may change before the answer.
fn lifetime(certificate: &str) -> Result<String, Failure> {
    let certificate = Certificate::from_pem(certificate.as_bytes())?;
    let end = date(certificate.expires()?);
    Ok(format!("from {}, valid until {end}", certificate.issuer()))
}

/// How long the certificate is still valid, for people.
fn validity(name: &str) -> String {
    if let Some(problem) = problem(name) {
        return format!("NOT WORKING: {problem}. To try again, restart the Cube ingress");
    }
    match days_left(name) {
        Ok(days @ 0..) => format!("certificate valid for {days} more days"),
        Ok(_) => "CERTIFICATE EXPIRED".to_owned(),
        Err(failure) => format!("NO CERTIFICATE: {failure}"),
    }
}

/// For how many days the certificate of a website is still valid.
pub fn days_left(name: &str) -> Result<i64, Failure> {
    let certificate = Certificate::from_pem(load(name)?.certificate.as_bytes())?;
    Ok(certificate.days_left()?.unwrap_or_default())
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

/// Warnings for everybody who looks at the server.
pub fn warnings(state: &State) -> Vec<String> {
    let soon = |site: &&Site| {
        problem(&site.name).is_some() || !days_left(&site.name).is_ok_and(|days| days > SOON)
    };
    let sites = state.sites.iter().filter(soon);
    sites
        .map(|site| {
            format!(
                "WARNING   {}: {}\n\
                 \u{20}         Replace it: qf site certificate {0} --certificate <file> --key <file>",
                site.name,
                validity(&site.name)
            )
        })
        .collect()
}
