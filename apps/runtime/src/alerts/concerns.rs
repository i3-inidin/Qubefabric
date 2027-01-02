//! Everything that somebody should hear of.

use std::collections::BTreeMap;

use qf_quorum::read;
use qf_runtime::{
    Condition, Cube, Level, Room, State, gateway_problem, halted, has_gateway, quarantine, status,
};
use qf_types::now;

use super::rules::Rules;
use crate::{backup, care, forward, logs, sites, storage, system, usage};

/// A Cube that runs for so many seconds has started well.
const STEADY: u64 = 30;

/// What was seen before.
#[derive(Default)]
pub(super) struct Watch {
    gateway_was_there: bool,
}

impl Watch {
    /// What is wrong right now, with a name for each.
    pub(super) fn look(&mut self, rules: &Rules) -> BTreeMap<String, String> {
        let mut all = BTreeMap::new();
        if let Some(reason) = halted() {
            all.insert("halted".to_owned(), format!("No Cube runs: {reason}"));
        } else {
            for cube in Cube::all().unwrap_or_default() {
                if let Some(text) = cube_down(&cube) {
                    all.insert(format!("cube {}", cube.name()), text);
                }
                if let Some(text) = cube_full(&cube, rules.cube_memory) {
                    all.insert(format!("use {}", cube.name()), text);
                }
            }
        }
        match Room::of(&logs::Disk, now()) {
            Ok(room) if matches!(room.level(), Level::Fine) => {}
            Ok(room) => {
                let text = format!("The disk with the logs fills up, {}", room.describe());
                all.insert("logs".to_owned(), text);
            }
            Err(failure) => {
                all.insert("logs".to_owned(), format!("The logs: {failure}"));
            }
        }
        if let Some(text) = forward::concern() {
            all.insert("forwarding".to_owned(), text);
        }
        let over = |used: u64, limit: u64| limit > 0 && used >= limit;
        if let Some((used, free)) = usage::disk()
            && over(used, rules.disk)
        {
            let text = format!("The disk of the server is {used} % full, {free} MiB are free");
            all.insert("disk".to_owned(), text);
        }
        if let Some((processor, memory)) = usage::average(None) {
            if over(processor, rules.processor) {
                let text = format!("The processors of the server are busy by {processor} %");
                all.insert("processor".to_owned(), text);
            }
            let used = usage::part_of_memory(memory);
            if over(used, rules.memory) {
                let text = format!("{used} % of the memory of the server are in use");
                all.insert("memory".to_owned(), text);
            }
        }
        if let Ok(Some(text)) = backup::warning() {
            all.insert("backup".to_owned(), format!("Backups: {text}"));
        }
        for (name, text) in read()
            .map(|state| sites::concerns(&state))
            .unwrap_or_default()
        {
            all.insert(format!("website {name}"), format!("Website {name}: {text}"));
        }
        all.extend(care::concerns());
        all.extend(system::concerns());
        all.extend(storage::concerns(rules.disk));
        self.gateway_was_there |= has_gateway();
        if let Some(problem) = gateway_problem() {
            all.insert("gateway".to_owned(), format!("Internet: {problem}"));
        } else if self.gateway_was_there && !has_gateway() {
            let text = "The gateway is not running. Nobody gets in or out";
            all.insert("gateway".to_owned(), text.to_owned());
        }
        all
    }
}

/// How much of its memory a Cube uses, if that reaches the limit.
fn cube_full(cube: &Cube, limit: u64) -> Option<String> {
    if limit == 0 {
        return None;
    }
    let (_, used) = usage::average(Some(cube.name()))?;
    let most = status(cube).ok()?.memory_limit_mib;
    let part = used.saturating_mul(100) / most.max(1);
    let name = cube.name();
    (part >= limit)
        .then(|| format!("Cube {name} uses {part} % of its memory, {used} of {most} MiB"))
}

/// Why a Cube is not running although it is supposed to, or that it is cut off.
fn cube_down(cube: &Cube) -> Option<String> {
    match quarantine(cube) {
        Ok(None) => {}
        Ok(Some(present)) => return Some(format!("Cube {} is {present}", cube.name())),
        Err(failure) => return Some(format!("Cube {}: {failure}", cube.name())),
    }
    if !cube.is_wanted() {
        return None;
    }
    let name = cube.name();
    let report = match status(cube) {
        Ok(report) => report,
        Err(failure) => return Some(format!("Cube {name}: {failure}")),
    };
    if let Some(planned) = &report.planned {
        let text = match (&report.waiting, &report.state) {
            (Some(reason), _) => format!("Cube {name} cannot start: {reason}"),
            (None, State::Ended(end)) if planned.failed => {
                format!("The latest run of cube {name} has failed: {end}")
            }
            _ => return None,
        };
        return Some(text);
    }
    if let Some(health) = &report.health
        && health.condition == Condition::Unhealthy
    {
        let detail = &health.detail;
        return Some(format!("Cube {name} runs, but does not work: {detail}"));
    }
    let reason = match report.state {
        State::Running { seconds, .. } if seconds >= STEADY => return None,
        // One that ends again and again is always just starting.
        State::Running { .. } | State::Starting | State::Ending => None,
        State::Ended(end) => Some(end.to_string()),
    };
    let reason = report.waiting.or(reason);
    let reason = reason.unwrap_or_else(|| "it does not get beyond its start".to_owned());
    Some(format!("Cube {name} is not running: {reason}"))
}
