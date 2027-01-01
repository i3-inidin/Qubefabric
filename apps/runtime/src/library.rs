//! Images that this server has fetched itself, and what became of them.
//!
//! Each one lies in a folder named by its digest. Accepting one means signing it
//! with the key of this server. From then on it is like any image that somebody
//! has signed elsewhere: signature and content are checked at every start.

use std::fs::{self, DirBuilder};
use std::io::ErrorKind;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

use qf_crypto::digest;
use qf_service::{DATA, store};
use qf_supply::{Found, Weaknesses};
use qf_types::{Digest, ErrorCode, Failure, OrFail, date, now, quoted};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::keys::trust;
use crate::{fetch, signer};

/// Largest description of an image. It names every package.
const LARGEST: u64 = 64 * 1024 * 1024;
const WHAT: &str = "cannot read the fetched image";

/// The few things that lists show. The rest would take long to read.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct About {
    name: String,
    fetched: u64,
    size: u64,
    system: Option<String>,
    packages: usize,
    /// Number of known weaknesses, if somebody has looked.
    weaknesses: Option<usize>,
}

/// Folder with everything about fetched images. The copies that Cubes start from
/// lie elsewhere.
pub fn place() -> PathBuf {
    Path::new(DATA).join("library")
}

/// Creates the folder. Others may pass through it, but not look inside.
pub fn prepare() -> Result<(), Failure> {
    let folder = |mode, path: &Path| DirBuilder::new().recursive(true).mode(mode).create(path);
    folder(0o711, &place())
        .and_then(|()| folder(0o700, &place().join("stock")))
        .or_fail(ErrorCode::Unavailable, WHAT)
}

/// Takes over an image that has been examined. The folder it comes from belongs
/// to a program without rights, so nothing but its parts is moved.
pub fn take(work: &Path) -> Result<Digest, Failure> {
    let data = read(&work.join("found.json"))?;
    let found: Found = parse(&data)?;
    let image = found.image()?;
    let store_failed = "cannot store the fetched image";
    let folder = folder(&image);
    if !folder.exists() {
        // Complete or not there at all.
        let draft = place().join("stock/draft");
        clear(&draft)?;
        let moved = fs::create_dir_all(&draft).and_then(|()| {
            for name in ["blobs", "index.json", "oci-layout"] {
                fs::rename(work.join(name), draft.join(name))?;
            }
            store(&draft.join("found.json"), &data)?;
            fs::rename(&draft, &folder)
        });
        moved.or_fail(ErrorCode::Unavailable, store_failed)?;
    }
    let about = About {
        name: found.acceptance.source.clone(),
        fetched: now(),
        size: found.size,
        system: found.acceptance.system.clone(),
        packages: found.acceptance.packages,
        weaknesses: match &found.acceptance.weaknesses {
            Weaknesses::Checked { found, .. } => Some(found.len()),
            Weaknesses::NotChecked { .. } => None,
        },
    };
    let about = serde_json::to_vec(&about).or_fail(ErrorCode::Invalid, store_failed)?;
    store(&folder.join("found.json"), &data)
        .and_then(|()| store(&folder.join("about.json"), &about))
        .or_fail(ErrorCode::Unavailable, store_failed)?;
    Ok(image)
}

/// Changes when the image is examined anew.
pub fn revision(image: &str) -> Result<String, Failure> {
    Ok(digest(&read(&expect(image)?.join("found.json"))?).to_string())
}

/// Everything a person should know before accepting an image.
pub fn preview_accept(image: &str) -> Result<String, Failure> {
    let folder = expect(image)?;
    let found: Found = parse(&read(&folder.join("found.json"))?)?;
    let mut text = format!(
        "Accept    {}\nImage     {}\n{}\nEffect    it may be started here. It is signed with the key of this server",
        found.acceptance.source,
        found.image()?,
        found.acceptance.details()
    );
    if !signer::is_trusted()? {
        text.push_str(
            "\nTrust     from now on, images signed with the key of this server are accepted",
        );
    }
    Ok(text)
}

/// Where an image lies, and everything known about it.
pub fn found(image: &str) -> Result<(PathBuf, Found), Failure> {
    let folder = expect(image)?;
    let found: Found = parse(&read(&folder.join("found.json"))?)?;
    found.image()?;
    Ok((folder, found))
}

/// Accepts an image.
pub fn accept(image: &str) -> Result<String, Failure> {
    let folder = expect(image)?;
    let found: Found = parse(&read(&folder.join("found.json"))?)?;
    found.sign(&folder, &signer::key()?)?;
    Ok(format!("the image {} is accepted", found.acceptance.source))
}

/// Says what removing an image means.
pub fn preview_remove(image: &str) -> Result<String, Failure> {
    let about = about(&expect(image)?)?;
    Ok(format!(
        "Remove    {}, fetched on {}\n\
         Effect    {} MiB get free. It can be fetched again, but has to be accepted anew.\n\
         \u{20}         Cubes keep running and starting: each keeps a copy of its own",
        about.name,
        date(about.fetched),
        about.size.div_ceil(1 << 20)
    ))
}

/// Removes an image.
pub fn remove(image: &str) -> Result<String, Failure> {
    let folder = expect(image)?;
    let name = about(&folder).map_or_else(|_| image.to_owned(), |about| about.name);
    clear(&folder)?;
    Ok(format!("the image {name} was removed"))
}

/// Lists all of them for people.
pub fn list() -> Result<String, Failure> {
    let mut lines = Vec::new();
    for (image, about, accepted) in all()? {
        let state = if accepted { "accepted" } else { "NOT ACCEPTED" };
        lines.push(format!(
            "{}\n  Image   {image}\n  State   {state}, fetched on {}\n  Folder  {}",
            about.name,
            date(about.fetched),
            folder(&image).display()
        ));
    }
    if lines.is_empty() {
        lines.push("this server has fetched no image".to_owned());
    }
    lines.extend(fetch::about());
    Ok(lines.join("\n"))
}

/// The same as data.
pub fn data() -> Result<Vec<Value>, Failure> {
    let images = all()?.into_iter();
    images
        .map(|(image, about, accepted)| {
            let mut data = serde_json::to_value(&about).or_fail(ErrorCode::Invalid, WHAT)?;
            data["image"] = json!(image.to_string());
            data["folder"] = json!(folder(&image));
            data["accepted"] = accepted.into();
            Ok(data)
        })
        .collect()
}

/// The latest first. What cannot be read is left out.
fn all() -> Result<Vec<(Digest, About, bool)>, Failure> {
    let entries = match fs::read_dir(place().join("stock")) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        entries => entries.or_fail(ErrorCode::Unavailable, "cannot list the images")?,
    };
    let trust = trust()?;
    let mut all: Vec<_> = entries
        .filter_map(|entry| {
            let name = entry.ok()?.file_name().into_string().ok()?;
            let image = Digest::parse(&format!("sha256:{name}")).ok()?;
            let folder = folder(&image);
            let accepted = trust.approve(&folder, &image).is_ok();
            Some((image, about(&folder).ok()?, accepted))
        })
        .collect();
    all.sort_by_key(|(_, about, _)| std::cmp::Reverse(about.fetched));
    Ok(all)
}

fn about(folder: &Path) -> Result<About, Failure> {
    parse(&read(&folder.join("about.json"))?)
}

/// The folder of an image that is there.
fn expect(image: &str) -> Result<PathBuf, Failure> {
    let digest = Digest::parse(image).or_fail(ErrorCode::Invalid, "digest of the image")?;
    let folder = folder(&digest);
    if folder.is_dir() {
        return Ok(folder);
    }
    let text = format!("this server has not fetched the image {}", quoted(image));
    Err(Failure::new(ErrorCode::Invalid, text))
}

/// Where a fetched image lies.
pub fn folder(image: &Digest) -> PathBuf {
    place().join("stock").join(image.hex())
}

fn parse<T: serde::de::DeserializeOwned>(data: &[u8]) -> Result<T, Failure> {
    serde_json::from_slice(data).or_fail(ErrorCode::Invalid, WHAT)
}

/// Reads a regular file. A pipe or device would block or never end.
pub fn read(path: &Path) -> Result<Vec<u8>, Failure> {
    let data = path.symlink_metadata();
    let data = data.or_fail(ErrorCode::Unavailable, WHAT)?;
    if !data.is_file() || data.len() > LARGEST {
        return Err(Failure::new(ErrorCode::Invalid, WHAT));
    }
    fs::read(path).or_fail(ErrorCode::Unavailable, WHAT)
}

/// Removes a folder, if it is there.
pub fn clear(folder: &Path) -> Result<(), Failure> {
    match fs::remove_dir_all(folder) {
        Err(error) if error.kind() != ErrorKind::NotFound => {
            Err(error).or_fail(ErrorCode::Unavailable, "cannot remove the image")
        }
        _ => Ok(()),
    }
}
