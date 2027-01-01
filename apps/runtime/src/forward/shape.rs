//! Brings logs into the form that the other side expects.

use qf_audit::{Line, Step};
use serde_json::{Value, json};

use super::collect::Batch;
use crate::usage;

/// One JSON object in each line.
pub(super) fn lines(batch: &Batch) -> String {
    let server = usage::host();
    let mut all = String::new();
    for Line {
        number,
        time,
        entry,
        ..
    } in &batch.audit
    {
        let line = json!({
            "time": time,
            "server": server,
            "source": "audit",
            "number": number,
            "actor": entry.actor,
            "action": entry.action,
            "target": entry.target,
            "order": entry.order,
            "step": entry.step,
            "detail": entry.detail,
        });
        all.push_str(&line.to_string());
        all.push('\n');
    }
    for output in &batch.outputs {
        for line in output.text.lines() {
            let line = json!({
                "time": batch.time,
                "server": server,
                "source": "cube",
                "cube": output.cube,
                "text": line,
            });
            all.push_str(&line.to_string());
            all.push('\n');
        }
    }
    all
}

/// As `OpenTelemetry` defines it: one part for the audit and one for each Cube.
pub(super) fn otlp(batch: &Batch) -> String {
    let server = usage::host();
    let mut parts = Vec::new();
    if !batch.audit.is_empty() {
        let records = batch.audit.iter().map(|line| {
            let entry = &line.entry;
            let (number, severity) = match entry.step {
                Step::Confirmed | Step::Done => (9, "INFO"),
                Step::Refused | Step::Unclear => (13, "WARN"),
                Step::Failed => (17, "ERROR"),
            };
            let step = serde_json::to_value(entry.step).unwrap_or_default();
            let step = step.as_str().unwrap_or_default();
            let words = [
                entry.actor.as_str(),
                &entry.action,
                &entry.target,
                step,
                &entry.detail,
            ];
            json!({
                "timeUnixNano": nanoseconds(line.time),
                "observedTimeUnixNano": nanoseconds(batch.time),
                "severityNumber": number,
                "severityText": severity,
                "body": { "stringValue": words.join(" ") },
                "attributes": [
                    attribute("qubefabric.number", &line.number.to_string()),
                    attribute("qubefabric.actor", &entry.actor),
                    attribute("qubefabric.action", &entry.action),
                    attribute("qubefabric.target", &entry.target),
                    attribute("qubefabric.order", &entry.order),
                    attribute("qubefabric.step", step),
                ],
            })
        });
        parts.push(part(&server, "qubefabric-audit", records.collect()));
    }
    for output in &batch.outputs {
        let records = output.text.lines().map(|line| {
            json!({
                "timeUnixNano": nanoseconds(batch.time),
                "observedTimeUnixNano": nanoseconds(batch.time),
                "body": { "stringValue": line },
            })
        });
        parts.push(part(&server, &output.cube, records.collect()));
    }
    json!({ "resourceLogs": parts }).to_string()
}

fn part(server: &str, service: &str, records: Vec<Value>) -> Value {
    json!({
        "resource": { "attributes": [
            attribute("service.name", service),
            attribute("service.namespace", "qubefabric"),
            attribute("host.name", server),
        ] },
        "scopeLogs": [{ "scope": { "name": "qubefabric" }, "logRecords": records }],
    })
}

fn attribute(key: &str, value: &str) -> Value {
    json!({ "key": key, "value": { "stringValue": value } })
}

/// Large numbers are texts there.
fn nanoseconds(time: u64) -> String {
    (u128::from(time) * 1_000_000_000).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forward::collect::Output;
    use qf_audit::Entry;

    fn batch() -> Batch {
        let entry = Entry {
            actor: "kim".to_owned(),
            action: "stop-cube".to_owned(),
            target: "cube web".to_owned(),
            order: String::new(),
            step: Step::Failed,
            detail: "line \"one\"\nline two".to_owned(),
        };
        Batch {
            audit: vec![Line {
                number: 7,
                time: 1000,
                previous: String::new(),
                entry,
            }],
            outputs: vec![Output {
                cube: "web".to_owned(),
                text: "first\nsecond\n".to_owned(),
            }],
            time: 2000,
        }
    }

    #[test]
    fn every_entry_is_one_line() {
        let text = lines(&batch());
        let all: Vec<Value> = text
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(all.len(), 3);
        assert_eq!(all[0]["step"], "failed");
        assert_eq!(all[2]["text"], "second");
    }

    #[test]
    fn open_telemetry_gets_one_part_for_each_source() {
        let data: Value = serde_json::from_str(&otlp(&batch())).unwrap();
        let parts = data["resourceLogs"].as_array().unwrap();
        assert_eq!(parts.len(), 2);
        let first = &parts[0]["scopeLogs"][0]["logRecords"][0];
        assert_eq!(first["timeUnixNano"], "1000000000000");
        assert_eq!(first["severityText"], "ERROR");
        let records = &parts[1]["scopeLogs"][0]["logRecords"];
        assert_eq!(records[1]["body"]["stringValue"], "second");
    }
}
