//! Says what an order would do, without doing it.
//!
//! A person decides on the basis of these texts. They name everything the
//! decision depends on, and nothing that changes by itself every second.

use std::path::Path;

use qf_supply::{Approval, Image, Trust};
use qf_types::{ErrorCode, Failure, Id, OrFail};
use qf_volume::{Volume, expect_room};

use crate::cube::Cube;
use crate::given::PLACE;
use crate::manifest::Manifest;
use crate::record::{Phase, Record};
use crate::remove::latest_generation;
use crate::runc;
use crate::start::check_server;
use crate::status::{Observed, observe, unclear};

/// Changes with every run of this Cube and with every step of it.
///
/// # Errors
///
/// Fails if the record is damaged.
pub fn revision(cube: &Cube) -> Result<String, Failure> {
    Ok(Record::load(cube)?.map_or_else(
        || "never started".to_owned(),
        |record| {
            let phase = match record.phase {
                Phase::Starting => "starting",
                Phase::Running { .. } => "running",
                Phase::Ended { .. } => "ended",
            };
            format!("{} {phase}", record.instance)
        },
    ))
}

/// Describes a start.
///
/// # Errors
///
/// Fails if it could not succeed, for example because of a missing signature.
pub fn preview_start(
    cube: &Cube,
    manifest: &Manifest,
    images: &Path,
    trust: &Trust,
) -> Result<String, Failure> {
    check_server()?;
    let approval = trust.approve(images, &manifest.image)?;
    Image::open(images, &approval)?;
    let previous = Record::load(cube)?;
    match previous.as_ref().map(|record| observe(cube, record)) {
        None | Some(Ok(Observed::Recorded(_) | Observed::Gone)) => {}
        Some(Err(failure)) => return Err(failure),
        Some(Ok(Observed::Remains)) => return Err(unclear(cube)),
        Some(Ok(_)) => {
            let text = format!("cube {} is already running", cube.name());
            return Err(Failure::new(ErrorCode::Conflict, text));
        }
    }
    let next = latest_generation(cube, previous.as_ref())? + 1;
    Ok(format!(
        "Start     cube {} as {}\n{}",
        cube.name(),
        cube.instance(next),
        contents(cube, manifest, &approval)?
    ))
}

/// Everything a manifest says, for people.
pub(crate) fn contents(
    cube: &Cube,
    manifest: &Manifest,
    approval: &Approval,
) -> Result<String, Failure> {
    runc::check(manifest.label)?;
    let program = match (&manifest.machine, &manifest.command) {
        (Some(machine), _) => format!("a virtual machine with {}", machine.describe()),
        (None, Some(command)) => format!("{command:?}"),
        (None, None) => "as set in the image".to_owned(),
    };
    let mut text = format!(
        "Image     {}\n\
         Signed by {}\n\
         {}\n\
         Label     {}, {}\n\
         Program   {program}\n\
         Limits    {} MiB memory, {} % of one processor core, {} processes",
        approval.digest(),
        approval.signer(),
        approval.acceptance(),
        manifest.label,
        manifest.label.boundary(),
        manifest.memory_mib,
        manifest.cpu_percent,
        manifest.processes,
    );
    let again = match &manifest.schedule {
        Some(_) => "when it is time",
        None if manifest.restart => {
            "after its program has ended, and after a restart of the server"
        }
        None => "never by itself",
    };
    let more = manifest.label.own_memory();
    if more > 0 {
        text = format!("{text},\n          and {more} MiB for its kernel");
    }
    if let Some(limit) = manifest.disk_mib_per_second {
        text = format!("{text},\n          {limit} MiB per second from and to the disk");
    }
    if let Some(limit) = manifest.network_mbit_per_second {
        text = format!("{text},\n          {limit} Mbit per second in and out");
    }
    if let Some(limit) = manifest.output_mib {
        text = format!("{text},\n          the latest {limit} MiB of its output are kept");
    }
    text = format!("{text}\nAgain     {again}");
    if let Some(schedule) = &manifest.schedule {
        text = format!("{text}\nTimes     now, and {}", schedule.describe());
    }
    if let Some(health) = &manifest.health {
        text = format!("{text}\nHealth    {}", health.describe());
    }
    if let Some(user) = &manifest.user {
        text = format!("{text}\nUser      {user:?}");
    }
    for (name, value) in &manifest.environment {
        text = format!("{text}\nVariable  {name} = {value:?}");
    }
    for file in &manifest.files {
        text = format!("{text}\nFile      {}", file.describe());
    }
    for secret in &manifest.secrets {
        let name = &secret.name;
        let variable = secret.variable.as_ref();
        let variable = variable.map_or_else(String::new, |variable| format!(" and as {variable}"));
        text = format!("{text}\nSecret    {name}, as the file {PLACE}/{name}{variable}");
    }
    if let Some(extends) = &manifest.extends {
        extends.expect(cube)?;
        let owner = &extends.cube;
        text = format!("{text}\nBelongs   to cube {owner}, starts after it and ends with it");
        for line in extends.describe() {
            text = format!("{text}\nShared    volume {line}");
        }
    }
    let owner = manifest.extends.as_ref().map(|one| one.cube.as_str());
    let needs = manifest.needs.iter().map(Id::as_str);
    let needs: Vec<&str> = needs.filter(|name| Some(*name) != owner).collect();
    if !needs.is_empty() {
        text = format!(
            "{text}\nNeeds     {}, started before it and stopped after it",
            needs.join(", ")
        );
    }
    for folder in &manifest.writable {
        let line = format!(
            "{:?}, {} MiB, lost at the end",
            folder.path, folder.size_mib
        );
        text = format!("{text}\nWritable  {line}");
    }
    for volume in &manifest.volumes {
        let name = Id::parse(&volume.name).or_fail(ErrorCode::Invalid, "volume name")?;
        let wanted = volume.size_mib;
        let place = volume.place(manifest.machine.is_some())?;
        let present = Volume::find(cube.name(), &name)?;
        let lies = present.as_ref().map_or(place.as_ref(), Volume::place);
        let at = lies.map_or_else(String::new, |name| format!(", on partition {name}"));
        let moves = volume.partition.is_some() && lies != place.as_ref();
        let (size, known) = match &present {
            None => {
                expect_room(lies, wanted)?;
                (wanted, "new and empty".to_owned())
            }
            Some(present) => {
                let (size, known) = (present.size_mib(), "keeps its data from before");
                if wanted > size {
                    expect_room(lies, wanted - size)?;
                    (wanted, format!("{known}, grows from {size} MiB"))
                } else if wanted < size {
                    let never = "volumes never get smaller";
                    (size, format!("{known} and its size, {never}"))
                } else {
                    (size, known.to_owned())
                }
            }
        };
        text = format!(
            "{text}\nVolume    {name} at {:?}, {size} MiB, encrypted, {known}{at}",
            volume.path
        );
        if moves {
            text = format!(
                "{text}\nNote      it stays where it is. Moving it is an order of its own:\n\
                 \u{20}         qf volume move"
            );
        }
    }
    Ok(text)
}

/// Describes a stop.
///
/// # Errors
///
/// Fails if the Cube is not running.
pub fn preview_stop(cube: &Cube, force: bool) -> Result<String, Failure> {
    let name = cube.name();
    let idle = format!(
        "Stop      cube {name}, which is not running at the moment\n\
         Effect    it is not started by itself any more"
    );
    let Some(record) = Record::load(cube)? else {
        if cube.is_wanted() {
            return Ok(idle);
        }
        let text = format!("cube {name} has never been started");
        return Err(Failure::new(ErrorCode::Invalid, text));
    };
    let observed = observe(cube, &record)?;
    if matches!(observed, Observed::Recorded(_) | Observed::Gone) && cube.is_wanted() {
        return Ok(idle);
    }
    match observed {
        Observed::Recorded(end) => {
            let text = format!("cube {name} has already ended, {end}");
            return Err(Failure::new(ErrorCode::Conflict, text));
        }
        Observed::Starting => {
            let text = format!("cube {name} is still starting");
            return Err(Failure::new(ErrorCode::Conflict, text));
        }
        Observed::Remains if force => {
            return Ok(format!(
                "End       everything that is left of {}\n\
                 Effect    its program cannot be identified and thus not be asked to finish,\n\
                 \u{20}         unsaved work is lost",
                cube.instance(record.generation)
            ));
        }
        Observed::Remains => return Err(unclear(cube)),
        Observed::Alive { .. } | Observed::Ending | Observed::Gone => {}
    }
    let instance = cube.instance(record.generation);
    Ok(if force && cube.asked_file().exists() {
        // The rest of the time is not named: it changes every second.
        format!(
            "End       {instance}\n\
             Effect    its program has already been asked to finish. Its {} s count from then.\n\
             \u{20}         When they are over, it is ended and its unsaved work is lost",
            record.stop_timeout_seconds
        )
    } else if force {
        format!(
            "End       {instance}\n\
             Effect    its program is asked to finish and gets {} s for it\n\
             \u{20}         If it needs longer, it is ended and its unsaved work is lost",
            record.stop_timeout_seconds
        )
    } else {
        format!(
            "Stop      {instance}\n\
             Effect    its program is asked to finish and gets {} s for it\n\
             \u{20}         If it needs longer, it keeps running unharmed",
            record.stop_timeout_seconds
        )
    })
}
