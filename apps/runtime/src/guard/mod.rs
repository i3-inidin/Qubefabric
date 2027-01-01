//! Protects the server itself: a firewall of its own, and stricter settings. All of
//! it is off until somebody wants it.
//!
//! Whoever locks themselves out cannot confirm that it works. So a new firewall is
//! only tried: without a confirmation, the one before comes back.

mod harden;
mod rules;

use std::fs;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::Duration;

use qf_quorum::read;
use qf_service::DATA;
use qf_types::{ErrorCode, Failure, OrFail, now};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::care::{load, save};
use crate::unknown;
use rules::{Doors, Net, Opening, apply, clear, is_there};

const INTERVAL: Duration = Duration::from_secs(5);
/// So many seconds somebody has to confirm that they still get in.
const TRIAL: u64 = 120;
/// Somebody else may have thrown the table away. Looked at after so many rounds.
const LOOK: u32 = 12;

/// What a person has decided.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
struct Guard {
    on: bool,
    /// Who reaches SSH and the web interface. Empty for everybody.
    managers: Vec<Net>,
    /// Further ports.
    more: Vec<Opening>,
}

/// The one before, until somebody has confirmed the present one.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Trial {
    before: Guard,
    until: u64,
}

impl Guard {
    fn load() -> Result<Self, Failure> {
        Ok(load(&file("guard.json"))?.unwrap_or_default())
    }

    fn parse(state: &str, managers: &str, more: &str) -> Result<Self, Failure> {
        let invalid = |text: String| Failure::new(ErrorCode::Invalid, text);
        let on = match state {
            "on" => true,
            "off" => false,
            _ => return Err(invalid("the firewall can be on or off".to_owned())),
        };
        let managers = parts(managers).map(|text| {
            Net::parse(text).ok_or_else(|| {
                let text = format!("{text:?} is no network. For example: 203.0.113.0/24");
                invalid(text)
            })
        });
        Ok(Self {
            on,
            managers: managers.collect::<Result<_, _>>()?,
            more: parts(more).map(Opening::parse).collect::<Result<_, _>>()?,
        })
    }

    fn save(&self) -> Result<(), Failure> {
        save(&file("guard.json"), self)
    }

    /// The doors as they have to be at the moment.
    fn doors(&self) -> Result<Doors, Failure> {
        let entries = read()?.entries;
        Ok(Doors {
            ssh: harden::ssh_ports().into_iter().collect(),
            managers: self.managers.clone(),
            cubes: entries.iter().map(|entry| entry.port.get()).collect(),
            more: self.more.clone(),
        })
    }

    /// Brings it into the kernel.
    fn apply(&self) -> Result<(), Failure> {
        if self.on {
            apply(&self.doors()?.table())
        } else {
            clear()
        }
    }
}

fn parts(text: &str) -> impl Iterator<Item = &str> {
    let parts = text.split([',', ' ']).map(str::trim);
    parts.filter(|part| !part.is_empty())
}

fn list(all: &[impl ToString]) -> String {
    let all: Vec<String> = all.iter().map(ToString::to_string).collect();
    all.join(", ")
}

/// Changes with everything that an order depends on.
pub fn base() -> Result<String, Failure> {
    let all = json!([
        Guard::load()?,
        harden::takes_passwords(),
        harden::is_kernel_strict()
    ]);
    Ok(qf_crypto::digest(all.to_string().as_bytes()).to_string())
}

/// Says what an order would do.
pub fn check(words: &[&str]) -> Result<String, Failure> {
    match words {
        ["guard-set", state, managers, more] => preview(&Guard::parse(state, managers, more)?),
        ["guard-keep"] => {
            expect_trial()?;
            Ok("Keep      the firewall as it is now. It does not return to the one before".to_owned())
        }
        ["guard-harden", passwords, kernel] => {
            let (refused, strict) = choices(passwords, kernel)?;
            let words = match (harden::takes_passwords(), refused) {
                (None, _) => "there is no SSH on this server",
                (_, true) => {
                    "only keys are accepted, no passwords. Who is signed in stays so"
                }
                (_, false) => "decided by the other settings of this server, as before",
            };
            let kernel = if strict {
                "strict. Ordinary users of the server learn nothing about the kernel and\n\
                 \u{20}         cannot load programs into it, and nobody on the network changes its \
                 ways"
            } else {
                "as before. Some settings only return with the next restart"
            };
            Ok(format!("SSH       {words}\nKernel    {kernel}"))
        }
        _ => Err(unknown()),
    }
}

fn preview(new: &Guard) -> Result<String, Failure> {
    if !new.on {
        return Ok("End       the firewall of Qubefabric\n\
             Effect    every program of this server can be reached from outside again, unless\n\
             \u{20}         something else prevents that"
            .to_owned());
    }
    let doors = new.doors()?;
    let ssh: Vec<u16> = doors.ssh.iter().copied().collect();
    let ssh = if ssh.is_empty() {
        "there is none".to_owned()
    } else {
        format!("port {}", list(&ssh))
    };
    let managers = if new.managers.is_empty() {
        "everybody".to_owned()
    } else {
        format!("only {}", list(&new.managers))
    };
    let cubes: Vec<u16> = doors.cubes.iter().copied().collect();
    let cubes = if cubes.is_empty() {
        "websites".to_owned()
    } else {
        format!("websites, and the ports {}", list(&cubes))
    };
    let more = if new.more.is_empty() {
        "nothing".to_owned()
    } else {
        list(&new.more)
    };
    Ok(format!(
        "Firewall  only lets in what is named here. Everything else gets no answer\n\
         SSH       {ssh}, for {managers}\n\
         Web       the interface of Qubefabric, for {managers}\n\
         Cubes     {cubes}. New ones are added by themselves\n\
         Further   {more}\n\
         Others    what another firewall refuses stays refused\n\
         Trial     for {} minutes. Without your confirmation that you still get in, the one\n\
         \u{20}         before comes back by itself",
        TRIAL / 60
    ))
}

fn choices(passwords: &str, kernel: &str) -> Result<(bool, bool), Failure> {
    let refuse = || {
        let text = "passwords can be refused or allowed, and the kernel strict or usual";
        Failure::new(ErrorCode::Invalid, text)
    };
    let refused = match passwords {
        "refused" => true,
        "allowed" => false,
        _ => return Err(refuse()),
    };
    match kernel {
        "strict" => Ok((refused, true)),
        "usual" => Ok((refused, false)),
        _ => Err(refuse()),
    }
}

/// Carries an order out.
pub fn run(words: &[&str]) -> Result<String, Failure> {
    match words {
        ["guard-set", state, managers, more] => {
            let new = Guard::parse(state, managers, more)?;
            // If one is being tried already, the one before that comes back.
            let before = trial()?.map_or_else(Guard::load, |trial| Ok(trial.before))?;
            if new.on {
                let until = now() + TRIAL;
                save(&file("trial.json"), &Trial { before, until })?;
            } else {
                forget_trial()?;
            }
            new.save()?;
            new.apply()?;
            Ok(if new.on {
                format!(
                    "the firewall is on. Confirm within {} minutes that you still get in: qf \
                     server firewall keep",
                    TRIAL / 60
                )
            } else {
                "the firewall is off".to_owned()
            })
        }
        ["guard-keep"] => {
            expect_trial()?;
            forget_trial()?;
            Ok("the firewall stays".to_owned())
        }
        ["guard-harden", passwords, kernel] => {
            let (refused, strict) = choices(passwords, kernel)?;
            if let Some(present) = harden::takes_passwords()
                && present == refused
            {
                harden::refuse_passwords(refused)?;
            }
            harden::set_kernel(strict)?;
            Ok("the settings are in use".to_owned())
        }
        _ => Err(unknown()),
    }
}

fn trial() -> Result<Option<Trial>, Failure> {
    load(&file("trial.json"))
}

fn expect_trial() -> Result<Trial, Failure> {
    trial()?.ok_or_else(|| {
        let text = "no firewall is being tried. Either it was confirmed, or the one before is back";
        Failure::new(ErrorCode::Conflict, text)
    })
}

fn forget_trial() -> Result<(), Failure> {
    match fs::remove_file(file("trial.json")) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        done => done.or_fail(ErrorCode::Unavailable, "the trial of the firewall"),
    }
}

/// Keeps the kernel as decided, for ever: after a restart, when ports open and
/// close, and when a trial ends.
pub fn keep() {
    let (mut present, mut round) = (None, 0_u32);
    loop {
        if let Ok(Some(trial)) = trial()
            && now() >= trial.until
            && trial.before.save().is_ok()
        {
            let _ = forget_trial();
            present = None;
            // Nothing else takes it away.
            if !trial.before.on {
                let _ = clear();
            }
        }
        round += 1;
        if let Ok(guard) = Guard::load() {
            let wanted = guard.on.then(|| guard.doors().map(|doors| doors.table()));
            match wanted {
                Some(Ok(table)) => {
                    let same = present.as_ref() == Some(&table);
                    if (!same || (round.is_multiple_of(LOOK) && !is_there()))
                        && apply(&table).is_ok()
                    {
                        present = Some(table);
                    }
                }
                Some(Err(_)) => {}
                None => present = None,
            }
        }
        sleep(INTERVAL);
    }
}

/// For people.
pub fn describe() -> Vec<String> {
    let Ok(guard) = Guard::load() else {
        return Vec::new();
    };
    if !guard.on {
        return vec!["Firewall  off".to_owned()];
    }
    let mut lines = vec![format!(
        "Firewall  on{}",
        if guard.more.is_empty() {
            String::new()
        } else {
            format!(", further ports: {}", list(&guard.more))
        }
    )];
    if let Ok(Some(_)) = trial() {
        let text = "WARNING   the firewall is only tried. Confirm it: qf server firewall keep";
        lines.push(text.to_owned());
    }
    lines
}

/// The same as data.
pub fn data() -> Result<Value, Failure> {
    let guard = Guard::load()?;
    let until = trial()?.map(|trial| trial.until);
    Ok(json!({
        "on": guard.on,
        "managers": list(&guard.managers),
        "more": list(&guard.more),
        "secondsLeft": until.map(|until| until.saturating_sub(now())),
        "passwords": harden::takes_passwords(),
        "keys": harden::has_key(),
        "strict": harden::is_kernel_strict(),
    }))
}

fn file(name: &str) -> PathBuf {
    Path::new(DATA).join("guard").join(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_firewall_is_read_as_it_is_shown() {
        let guard = Guard::parse("on", "203.0.113.0/24, 2001:db8::1", "25 53/udp").unwrap();
        assert_eq!(list(&guard.managers), "203.0.113.0/24, 2001:db8::1/128");
        assert_eq!(list(&guard.more), "25, 53/udp");
        assert!(Guard::parse("on", "somebody", "").is_err());
        assert!(Guard::parse("maybe", "", "").is_err());
        assert_eq!(choices("refused", "usual").unwrap(), (true, false));
        assert!(choices("no", "usual").is_err());
    }
}
