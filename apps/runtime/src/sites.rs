//! Websites of this server.

use std::fs::{self, DirBuilder, File};
use std::io::ErrorKind;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

use qf_capability::Site;
use qf_crypto::{Certificate, digest};
use qf_quorum::{Change, State, change, read};
use qf_runtime::{Cube, State as CubeState, status, write_settings};
use qf_service::{DATA, store};
use qf_types::{ErrorCode, Failure, Id, OrFail};
use serde::{Deserialize, Serialize};

use crate::envoy::{Ready, files};
use crate::hidden::Hidden;
use crate::ports;
use crate::tell::{tell, unknown_cube};

/// From here on, everybody who looks at the server is told that a certificate
/// expires soon.
const SOON: i64 = 14;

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

    fn describe(&self) -> Result<String, Failure> {
        let certificate = Certificate::from_pem(self.certificate.as_bytes())?;
        let days = certificate.days_left()?.unwrap_or_default();
        Ok(format!(
            "from {}, valid for {days} more days",
            certificate.issuer()
        ))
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
         \u{20}         the firewall in front of this server{missing}{}",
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
         Effect    new visitors get the new one. Nobody is interrupted",
        validity(name),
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
    let state = change(Change::AddSite(site.clone()))?;
    let left = settle(&state);
    drop(lock);
    let told = tell(&[&site.cube, &Id::ingress(), &Id::internet()]);
    let text = format!("published: {site}{}", receiver());
    told.permitted(&with(&text, &left))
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
            Err(failure) => left.push(format!("{} does not work: {failure}", site.name)),
        }
    }
    if let Err(failure) = write_settings(&Id::ingress(), &files(&sites)) {
        left.push(failure.to_string());
    }
    left
}

fn ready(site: &Site) -> Result<Ready, Failure> {
    let stored = load(&site.name)?;
    let key = String::from_utf8(stored.key.open()?);
    Ok(Ready {
        site: site.clone(),
        certificate: stored.certificate,
        key: key.or_fail(ErrorCode::Invalid, "private key")?,
    })
}

/// How long the certificate is still valid, for people.
fn validity(name: &str) -> String {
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
    let soon = |site: &&Site| !days_left(&site.name).is_ok_and(|days| days > SOON);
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
