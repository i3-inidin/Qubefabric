//! Makes the settings of a Cube from what a fetched image says about itself.
//!
//! Images are made for other platforms, where a program may begin with many
//! rights and write everywhere. What that means for a Cube is worked out here, so
//! that nobody has to. It is only a suggestion: whoever starts the Cube sees all
//! of it and can change it before.

use qf_supply::{Found, Reference};
use qf_types::{ErrorCode, Failure, Id, OrFail, is_visible};
use serde_json::{Map, Value, json};

use crate::{kms, library, secrets};

/// Images from this size on usually need more memory.
const LARGE: u64 = 150 * 1024 * 1024;

/// Describes a Cube for this image, as data. `name` may be empty.
pub fn describe(image: &str, name: &str) -> Result<String, Failure> {
    let (folder, found) = library::found(image)?;
    let name = if name.is_empty() {
        usual_name(&found.acceptance.source)
    } else {
        Id::parse(name).or_fail(ErrorCode::Invalid, "invalid Cube name")?
    };
    let mut suggestion = suggest(&found, &name, kms::current()?.is_some());
    suggestion["folder"] = json!(folder);
    if let Some(secret) = suggestion["password"]["secret"].as_str() {
        let missing = !secrets::exists(secret)?;
        suggestion["password"]["missing"] = missing.into();
    }
    Ok(suggestion.to_string())
}

/// The last part of the name of the image, as far as it can be that of a Cube.
fn usual_name(source: &str) -> Id {
    let image = Reference::parse(source).map(|reference| reference.name);
    let image = image.unwrap_or_default();
    let last = image.rsplit('/').next().unwrap_or_default();
    let clean = last.replace(['.', '_'], "-");
    let short: String = clean.chars().take(40).collect();
    match Id::parse(short.trim_matches('-')) {
        Ok(name) if !name.is_internet() => name,
        _ => Id::parse("cube").unwrap_or_else(|_| Id::ingress()),
    }
}

/// A password that the program wants to have at its first start.
struct Password {
    secret: String,
    variable: String,
    /// A second variable, for the name that belongs to it.
    account: Option<String>,
}

fn suggest(found: &Found, name: &Id, kms: bool) -> Value {
    let hints = found.hints.clone().unwrap_or_default();
    let memory: u64 = if found.size > LARGE { 1024 } else { 512 };
    let mut data = data_folders(&found.folders);
    if data.is_empty() {
        // Some images name none, but give away what is meant for their data.
        let hidden = hints.folders.iter().filter(|path| is_for_data(path));
        data = data_folders(&hidden.cloned().collect::<Vec<_>>());
    }
    let mut writable: Vec<Value> = Vec::new();
    let mut add = |path: &str, size: u64| {
        writable.push(json!({ "path": path, "sizeMib": size }));
    };
    let taken = |path: &str| data.iter().any(|other| overlap(path, other));
    if !taken("/tmp") {
        add("/tmp", 64);
    }
    for path in hints.folders.iter().filter(|path| !taken(path)) {
        add(path, if path.starts_with("/run") { 16 } else { 64 });
    }
    let mut volumes = Vec::new();
    for (index, path) in data.iter().enumerate() {
        if kms {
            let name = match index {
                0 => "data".to_owned(),
                _ => format!("data-{}", index + 1),
            };
            volumes.push(json!({ "name": name, "path": path, "sizeMib": 2048 }));
        } else {
            add(path, 256);
        }
    }
    let password = password(&hints.variables, name);
    let mut environment = Map::new();
    let mut used = Vec::new();
    if let Some(password) = &password {
        let file = format!("/run/secrets/{}", password.secret);
        environment.insert(format!("{}_FILE", password.variable), file.into());
        used.push(json!({ "name": password.secret }));
        if let Some(account) = &password.account {
            environment.insert(account.clone(), "root".into());
        }
    }
    let mut manifest = json!({
        "version": 1,
        "image": found.acceptance.image,
        "label": "L1",
        "environment": environment,
        "secrets": used,
        "memoryMib": memory,
        "cpuPercent": 100,
        "processes": 512,
        "writable": writable,
        "volumes": volumes,
        "stopTimeoutSeconds": 30,
        "restart": true,
    });
    if let Some(user) = &hints.user {
        manifest["user"] = json!(user);
    }
    let fixed = found.command.get(..found.entrypoint).unwrap_or_default();
    json!({
        "name": name.as_str(),
        "manifest": manifest,
        "command": found.command,
        "entrypoint": fixed,
        "ports": found.ports,
        "data": data,
        "password": password.map(|one| json!({ "secret": one.secret, "variable": one.variable })),
        "notes": notes(found, &data, kms),
    })
}

/// The folders in which the image wants to keep something, without those that no
/// Cube can have.
fn data_folders(named: &[String]) -> Vec<String> {
    let mut data: Vec<String> = Vec::new();
    for folder in named {
        let folder = folder.trim_end_matches('/');
        let parts = folder.strip_prefix('/').unwrap_or_default().split('/');
        let mut clean = folder.chars().all(is_visible);
        for (index, part) in parts.enumerate() {
            clean &= !matches!(part, "" | "." | "..");
            clean &= index > 0 || !matches!(part, "proc" | "sys" | "dev");
        }
        if clean && !data.iter().any(|other| overlap(folder, other)) {
            data.push(folder.to_owned());
        }
    }
    data
}

fn is_for_data(path: &str) -> bool {
    path == "/data" || path.starts_with("/var/lib/")
}

fn overlap(one: &str, other: &str) -> bool {
    let within = |path: &str, folder: &str| {
        let rest = path.strip_prefix(folder);
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    };
    within(one, other) || within(other, one)
}

/// Finds the one password without which a database does not begin. Images that know
/// several mostly mean those of other services.
fn password(variables: &[String], name: &Id) -> Option<Password> {
    let all: Vec<&String> = variables
        .iter()
        .filter(|variable| variable.ends_with("PASSWORD"))
        .collect();
    let root = all.iter().find(|variable| variable.contains("ROOT_"));
    let variable = match (root, all.as_slice()) {
        (Some(root), _) => *root,
        (None, [only]) => *only,
        _ => return None,
    };
    let account = variable.replace("PASSWORD", "USERNAME");
    Some(Password {
        secret: format!("{name}-password"),
        account: variables.contains(&account).then_some(account),
        variable: variable.clone(),
    })
}

fn notes(found: &Found, data: &[String], kms: bool) -> Vec<String> {
    let mut notes = Vec::new();
    let beginning = matches!(found.user.split(':').next(), None | Some("" | "root" | "0"));
    match &found.hints {
        None => notes.push(
            "An earlier version of Qubefabric has fetched this image. Fetch it again, and its \
             files are looked at as well."
                .to_owned(),
        ),
        Some(hints) => {
            if let Some(user) = &hints.user {
                notes.push(format!(
                    "The image wants to begin as root and to become {user} later. In a Cube it is \
                     {user} from the beginning."
                ));
            } else if beginning {
                notes.push(
                    "The image names no user, so it is root inside of its Cube. That gives it no \
                     rights on the server, and it cannot become another user."
                        .to_owned(),
                );
            }
            if !hints.filled.is_empty() {
                notes.push(format!(
                    "The image brings files in {}. The Cube sees an empty folder there.",
                    hints.filled.join(", ")
                ));
            }
        }
    }
    if !kms && !data.is_empty() {
        notes.push(format!(
            "This server is not connected to a KMS, so there are no volumes yet. EVERYTHING IN {} \
             IS LOST AT EVERY STOP. Good for a try, not for anything else.",
            data.join(", ")
        ));
    }
    if found.command.is_empty() {
        notes.push("The image names no program. Please add a command.".to_owned());
    }
    notes
}

#[cfg(test)]
mod tests {
    use super::*;
    use qf_runtime::Manifest;

    fn found(source: &str, folders: &[&str], hints: Value) -> Found {
        let image = format!("sha256:{}", "a".repeat(64));
        let found = json!({
            "acceptance": {
                "version": 1, "image": image, "source": source, "claims": {},
                "components": image, "packages": 0, "system": null,
                "weaknesses": { "state": "notChecked", "reason": "a test" },
            },
            "list": "", "command": ["/entry.sh", "serve"], "entrypoint": 1, "user": "",
            "folders": folders, "ports": ["80/tcp"], "hints": hints, "size": 1024,
        });
        serde_json::from_value(found).unwrap()
    }

    fn manifest(suggestion: &Value) -> Manifest {
        Manifest::parse(suggestion["manifest"].to_string().as_bytes()).unwrap()
    }

    #[test]
    fn a_database_gets_its_password_and_a_place_for_its_data() {
        let hints = json!({
            "user": "mongodb", "folders": ["/data/db/tmp", "/run"], "filled": [],
            "variables": ["MONGO_ROOT_USERNAME", "MONGO_ROOT_PASSWORD", "OTHER_PASSWORD"],
        });
        let found = found("mongo:8", &["/data/db/", "/data/configdb"], hints);
        let name = usual_name(&found.acceptance.source);
        let kept = suggest(&found, &name, true);
        let parsed = manifest(&kept);
        assert_eq!(parsed.user.as_deref(), Some("mongodb"));
        assert_eq!(parsed.volumes.len(), 2);
        assert_eq!(parsed.writable.len(), 2);
        assert_eq!(parsed.secrets[0].name, "mongo-password");
        let file = &parsed.environment["MONGO_ROOT_PASSWORD_FILE"];
        assert_eq!(file, "/run/secrets/mongo-password");
        assert_eq!(parsed.environment["MONGO_ROOT_USERNAME"], "root");
        assert_eq!(kept["entrypoint"], json!(["/entry.sh"]));
        let lost = suggest(&found, &name, false);
        assert!(manifest(&lost).volumes.is_empty());
        assert_eq!(manifest(&lost).writable.len(), 4);
        assert!(lost["notes"].to_string().contains("IS LOST"));
    }

    #[test]
    fn nothing_of_an_image_breaks_the_suggestion() {
        let folders = [
            "/", "relative", "/a/../b", "/proc/x", "/tmp", "/srv", "/srv/a",
        ];
        let found = found("example.org/a/My_App", &folders, Value::Null);
        let suggestion = suggest(&found, &usual_name("example.org/a/my_app.x"), false);
        assert_eq!(suggestion["name"], "my-app-x");
        assert_eq!(suggestion["data"], json!(["/tmp", "/srv"]));
        assert_eq!(manifest(&suggestion).writable.len(), 2);
        assert!(suggestion["password"].is_null());
        assert!(suggestion["notes"].to_string().contains("Fetch it again"));
    }

    #[test]
    fn a_folder_for_data_is_recognised_by_its_name() {
        let hints = json!({
            "user": "redis", "folders": ["/data", "/home/redis", "/run"], "filled": [],
            "variables": [],
        });
        let found = found("redis:8", &[], hints);
        let kept = suggest(&found, &usual_name("redis:8"), true);
        assert_eq!(kept["data"], json!(["/data"]));
        assert_eq!(manifest(&kept).volumes.len(), 1);
        let lost = suggest(&found, &usual_name("redis:8"), false);
        assert!(lost["notes"].to_string().contains("EVERYTHING IN /data"));
    }

    #[test]
    fn every_image_has_a_name_for_its_cube() {
        for (source, name) in [
            ("docker.io/library/nginx:1.29", "nginx"),
            ("example.org/internet", "cube"),
            ("something else", "cube"),
        ] {
            assert_eq!(usual_name(source).as_str(), name);
        }
    }

    #[test]
    fn several_passwords_mean_other_services() {
        let name = usual_name("nextcloud");
        let all = |names: &[&str]| {
            let names: Vec<String> = names.iter().map(|&name| name.to_owned()).collect();
            password(&names, &name).map(|one| one.variable)
        };
        assert_eq!(all(&["MYSQL_PASSWORD", "ADMIN_PASSWORD"]), None);
        assert_eq!(
            all(&["POSTGRES_PASSWORD", "POSTGRES_USER"]).unwrap(),
            "POSTGRES_PASSWORD"
        );
        assert_eq!(all(&["A_USER"]), None);
    }
}
