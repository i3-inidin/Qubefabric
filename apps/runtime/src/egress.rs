//! The gateway to the internet, as something that people look after.

use qf_runtime::{Allowance, gateway_age, gateway_problem, gateway_use, has_gateway};
use qf_types::{ErrorCode, Failure, Id};
use serde_json::{Value, json};

use crate::usage;

fn words(limits: Allowance) -> String {
    let processor = limits.cpu_percent.map_or_else(
        || "as much of the processor as there is".to_owned(),
        |percent| format!("{percent} % of a core"),
    );
    format!("{} MiB memory, {processor}", limits.memory_mib)
}

/// Changes with the limits.
pub fn limits_revision() -> String {
    words(Allowance::present())
}

/// Changes with every new gateway.
pub fn revision() -> String {
    gateway_use().map_or_else(|| "none".to_owned(), |present| present.instance)
}

/// Says what other limits mean.
pub fn preview_limits(memory: &str, processor: &str) -> Result<String, Failure> {
    let limits = Allowance::parse(memory, processor)?;
    let before = Allowance::present();
    if limits == before {
        let text = "the gateway has exactly these limits already";
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    let used = gateway_use().map_or(0, |present| present.memory_mib);
    if used >= limits.memory_mib {
        let text = format!("the gateway uses {used} MiB at the moment, please give it more");
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    Ok(format!(
        "Limit     the gateway to the internet\n\
         Before    {}\n\
         From now  {}\n\
         Effect    at once, nobody is cut off. If it ever needs more memory than that, it\n\
         \u{20}         ends with all its connections, and a new one starts by itself",
        words(before),
        words(limits)
    ))
}

/// Sets other limits.
pub fn limit(memory: &str, processor: &str) -> Result<String, Failure> {
    let limits = Allowance::parse(memory, processor)?;
    limits.apply()?;
    Ok(format!("the gateway may use {}", words(limits)))
}

/// Says what a new gateway means.
pub fn preview_restart() -> Result<String, Failure> {
    if !has_gateway() {
        let text = "the gateway is not running, and starts by itself as soon as it can";
        return Err(Failure::new(ErrorCode::Conflict, text));
    }
    Ok(
        "Restart   the gateway to the internet\n\
        Effect    a new one takes over within a few seconds, with the same permissions\n\
        Lost      all connections between Cubes and the internet are cut off, those of\n\
        \u{20}         visitors as well. What was under way has to be tried again"
            .to_owned(),
    )
}

/// Replaces it by a new one.
pub fn restart() -> Result<String, Failure> {
    qf_runtime::restart_gateway()?;
    Ok("another gateway has taken over".to_owned())
}

/// Everything about it, as data.
pub fn data() -> Value {
    let limits = Allowance::present();
    json!({
        "running": has_gateway(),
        "problem": gateway_problem(),
        "run": gateway_use().map(|present| present.instance),
        "seconds": gateway_age(),
        "memoryLimitMib": limits.memory_mib,
        "cpuLimitPercent": limits.cpu_percent,
        "usage": usage::present()(&Id::internet()),
    })
}
