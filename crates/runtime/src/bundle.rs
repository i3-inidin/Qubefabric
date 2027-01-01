//! Prepares the folder a run starts from: file system and configuration.

use std::fs::{self, DirBuilder, Permissions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt, chown, symlink};

use qf_supply::Image;
use qf_types::{ErrorCode, Failure, OrFail};
use qf_volume::Opened;

use crate::cube::Cube;
use crate::extension::{Attached, Numbers};
use crate::given::{self, Secret};
use crate::manifest::Manifest;
use crate::settings::settings;
use crate::spec::{self, Plan};
use crate::{files, machine, network, unpack, user};

/// What a run gets in addition to its image.
pub(crate) struct Data<'a> {
    pub(crate) volumes: &'a [Opened],
    pub(crate) attached: Option<&'a Attached>,
    pub(crate) secrets: &'a [Secret],
}

/// Builds the folder from the verified image. An older one is replaced.
/// Returns the user number the program will have on the server.
pub(crate) fn build(
    cube: &Cube,
    instance: &str,
    image: &Image,
    manifest: &Manifest,
    data: &Data<'_>,
    first_user: u32,
) -> Result<u32, Failure> {
    let Data {
        volumes,
        attached,
        secrets,
    } = *data;
    remove(cube)?;
    let folder = cube.bundle();
    let root = folder.join("root");
    let prepare = || -> io::Result<()> {
        // Only root and this Cube's own user may enter.
        DirBuilder::new().mode(0o710).create(&folder)?;
        chown(&folder, Some(0), Some(first_user))?;
        fs::set_permissions(&folder, Permissions::from_mode(0o710))?;
        fs::create_dir(&root)?;
        chown(&root, Some(first_user), Some(first_user))?;
        fs::set_permissions(&root, Permissions::from_mode(0o755))
    };
    prepare().or_fail(ErrorCode::Unavailable, "cannot create Cube folder")?;
    unpack::unpack(image, &root, first_user)?;
    network::write_names(&root, cube.name(), first_user).or_fail(
        ErrorCode::Unavailable,
        "cannot write the names of other Cubes",
    )?;

    files::write(&manifest.files, &root, first_user)
        .or_fail(ErrorCode::Invalid, "cannot write the files of the manifest")?;

    let user = user::resolve(
        manifest.user.as_ref().unwrap_or(&image.defaults().user),
        &root,
    )?;
    let (numbers, user) = match attached {
        Some(attached) => Numbers::borrow(first_user, user, attached),
        None => (Numbers::new(first_user), user),
    };
    for volume in volumes {
        volume.hand_over(first_user, user.user, user.group)?;
    }
    let settings = settings(cube.name(), numbers.group(user.group))?;
    let place = given::lay_out(cube, secrets, numbers.group(user.group))?;
    let own_user = numbers.user(user.user);
    let device = match &manifest.machine {
        Some(_) => machine::device(cube.name(), own_user)?,
        None => None,
    };
    let plan = Plan {
        settings: settings.as_deref(),
        secrets,
        secrets_folder: place.as_deref(),
        name: cube.name(),
        instance,
        manifest,
        volumes,
        defaults: image.defaults(),
        user,
        numbers,
        attached,
        device: device.as_deref(),
    };
    let what = "cannot write Cube configuration";
    let config = serde_json::to_vec_pretty(&spec::describe(&plan)?);
    let config = config.or_fail(ErrorCode::Invalid, what)?;
    given::configure(cube, &config)
        .and_then(|file| symlink(file, folder.join("config.json")))
        .or_fail(ErrorCode::Unavailable, what)?;
    Ok(own_user)
}

/// Removes the folder of the previous run, if there is one.
pub(crate) fn remove(cube: &Cube) -> Result<(), Failure> {
    machine::remove_device(cube.name())?;
    match fs::remove_dir_all(cube.bundle()) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            Err(error).or_fail(ErrorCode::Unavailable, "cannot remove the previous run")
        }
        _ => Ok(()),
    }
}
