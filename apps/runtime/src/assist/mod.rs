//! A language model that explains what is going on here and may suggest a change.
//!
//! It is optional and has no rights at all. It reads what the person who asks can see
//! anyway, and it can only name an order. That order then takes the usual way: a
//! preview, and a person who confirms it.

mod facts;
mod model;

use std::fs::{self, DirBuilder};
use std::io::ErrorKind;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

use qf_audit::{Entry, Journal, Step, Writer};
use qf_protocol::{CareOrder, Order};
use qf_service::DATA;
use qf_types::{ErrorCode, Failure, Id, OrFail, now};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::care::{load, save};
use crate::job::Job;
use crate::{input, unknown};
use model::Model;

const WHAT: &str = "the assistant";
const JOB: Job = Job {
    name: "assist",
    what: "answering a question",
};
/// Questions that are kept for each account.
const KEPT: usize = 20;
/// So many of them are sent along, so that somebody can ask further.
const RECALLED: usize = 5;
const LONGEST_QUESTION: usize = 4000;

/// A question and what became of it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Turn {
    at: u64,
    question: String,
    /// The Cube that it is about, if any.
    cube: String,
    answer: Option<String>,
    /// An order that it suggests.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    proposal: Option<Order>,
    failure: Option<String>,
}

/// What comes with a question.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Question {
    question: String,
    cube: String,
    /// Whether the model may read what this Cube has written.
    output: bool,
}

fn place() -> PathBuf {
    Path::new(DATA).join("assist")
}

fn talk_of(account: &str) -> Result<PathBuf, Failure> {
    let account = Id::parse(account).or_fail(ErrorCode::Invalid, "account")?;
    Ok(place().join("talks").join(format!("{account}.json")))
}

/// Whether this is about the assistant.
pub fn knows(words: &[&str]) -> bool {
    let first = words.first().copied().unwrap_or_default();
    first == "assist" || first.starts_with("assist-")
}

/// Names the state an order depends on.
pub fn base() -> Result<String, Failure> {
    Ok(Model::load()?.map_or_else(|| "none".to_owned(), |model| model.about()))
}

/// Says what an order would do.
pub fn check(words: &[&str]) -> Result<String, Failure> {
    match words {
        ["assist-set"] => Model::parse(&input()?)?.preview(),
        ["assist-off"] => {
            let model = expect_model()?;
            Ok(format!(
                "End       the assistant {}\n\
                 Effect    nothing is sent there any more. All questions and answers are deleted",
                model.about()
            ))
        }
        _ => Err(unknown()),
    }
}

fn expect_model() -> Result<Model, Failure> {
    let missing = || Failure::new(ErrorCode::Invalid, "there is no assistant");
    Model::load()?.ok_or_else(missing)
}

/// Carries out an order or a question. A question is answered later.
pub fn run(words: &[&str]) -> Result<String, Failure> {
    match words {
        ["assist-set"] => {
            let mut folder = DirBuilder::new();
            let created = folder.recursive(true).mode(0o700).create(place());
            created.or_fail(ErrorCode::Unavailable, WHAT)?;
            let model = Model::parse(&input()?)?;
            model.store()?;
            Ok(format!("{} can be asked now", model.about()))
        }
        ["assist-off"] => {
            expect_model()?;
            match fs::remove_dir_all(place()) {
                Err(error) if error.kind() != ErrorKind::NotFound => {
                    Err(error).or_fail(ErrorCode::Unavailable, WHAT)
                }
                _ => Ok("there is no assistant any more".to_owned()),
            }
        }
        ["assist", account, "data"] => talk(account).map(|data| data.to_string()),
        ["assist", account] => latest(account),
        ["assist-ask", account] => {
            let data = input()?;
            let question: Question =
                serde_json::from_slice(&data).or_fail(ErrorCode::Invalid, "question")?;
            question.check(&expect_model()?)?;
            JOB.begin(&["assist-work", account], &data)?;
            Ok("the assistant is thinking about it".to_owned())
        }
        ["assist-cancel"] => {
            JOB.cancel()?;
            Ok("the answer is not awaited any more".to_owned())
        }
        ["assist-forget", account] => {
            save(&talk_of(account)?, &Vec::<Turn>::new())?;
            Ok("your questions and the answers are deleted".to_owned())
        }
        _ => Err(unknown()),
    }
}

impl Question {
    fn check(&self, model: &Model) -> Result<(), Failure> {
        let invalid = |text: String| Err(Failure::new(ErrorCode::Invalid, text));
        if self.question.trim().is_empty() || self.question.len() > LONGEST_QUESTION {
            return invalid(format!("a question has 1 to {LONGEST_QUESTION} characters"));
        }
        if !self.cube.is_empty() {
            if !crate::cube(&self.cube)?.exists() {
                return invalid(format!("there is no cube {}", self.cube));
            }
        } else if self.output {
            return invalid("please say whose output it may read".to_owned());
        }
        if self.output && !model.own {
            return invalid(
                "what a Cube has written does not go to a model that somebody else runs".to_owned(),
            );
        }
        Ok(())
    }
}

/// What a person has asked so far.
fn turns(account: &str) -> Result<(Vec<Turn>, bool), Failure> {
    let mut turns: Vec<Turn> = load(&talk_of(account)?)?.unwrap_or_default();
    let busy = JOB.is_running();
    for turn in &mut turns {
        // The process has ended with the server.
        if !busy && turn.answer.is_none() && turn.failure.is_none() {
            turn.failure = Some("it was interrupted, please ask again".to_owned());
        }
    }
    Ok((turns, busy))
}

/// The same as data.
fn talk(account: &str) -> Result<Value, Failure> {
    let model = Model::load()?.map(|model| model.data());
    let (turns, busy) = turns(account)?;
    let turns = turns.iter().map(|turn| {
        // As text, because the order of its fields matters for confirming it.
        let proposal = turn.proposal.as_ref().map(serde_json::to_string);
        json!({
            "at": turn.at,
            "question": turn.question,
            "cube": turn.cube,
            "answer": turn.answer,
            "proposal": proposal.and_then(Result::ok),
            "failure": turn.failure,
        })
    });
    let turns: Vec<Value> = turns.collect();
    Ok(json!({ "model": model, "busy": busy, "turns": turns }))
}

/// The latest answer, for people.
fn latest(account: &str) -> Result<String, Failure> {
    let Some(model) = Model::load()? else {
        return Ok("there is no assistant, see: qf assistant set".to_owned());
    };
    let (turns, _) = turns(account)?;
    let Some(turn) = turns.last() else {
        return Ok(format!(
            "{} can be asked, see: qf assistant ask",
            model.about()
        ));
    };
    let answer = match (&turn.answer, &turn.failure) {
        (Some(answer), _) => answer.as_str(),
        (None, Some(failure)) => failure.as_str(),
        (None, None) => "it is still thinking about it",
    };
    let mut text = format!("{}\n\n{answer}", turn.question);
    if let Some(order) = &turn.proposal {
        let order = serde_json::to_string(order).unwrap_or_default();
        text.push_str(&format!("\n\nIt suggests this order: {order}"));
    }
    Ok(text)
}

/// The process that waits for one answer. It ends with it.
pub fn work(account: &str) -> Result<(), Failure> {
    let data = input()?;
    let _lock = JOB.enter()?;
    let question: Question =
        serde_json::from_slice(&data).or_fail(ErrorCode::Invalid, "question")?;
    let file = talk_of(account)?;
    let mut turns: Vec<Turn> = load(&file)?.unwrap_or_default();
    let keep = turns.len().saturating_sub(KEPT - 1);
    turns.drain(..keep);
    let earlier = turns.clone();
    turns.push(Turn {
        at: now(),
        question: question.question.clone(),
        cube: question.cube.clone(),
        ..Turn::default()
    });
    save(&file, &turns)?;
    JOB.started()?;
    let result = expect_model().and_then(|model| {
        // Never what was asked or answered, only that information has left the server.
        Writer.record(Entry {
            actor: account.to_owned(),
            action: "ask-assistant".to_owned(),
            target: model.about(),
            order: String::new(),
            step: Step::Done,
            detail: question.about(),
        })?;
        let facts = facts::collect(&question)?;
        model.ask(&earlier, &facts, &question.question)
    });
    if let Some(turn) = turns.last_mut() {
        match result {
            Ok(text) => {
                let (answer, proposal) = split(&text);
                turn.answer = Some(answer);
                turn.proposal = proposal;
            }
            Err(failure) => turn.failure = Some(failure.to_string()),
        }
    }
    save(&file, &turns)
}

impl Question {
    /// What the model gets to see.
    fn about(&self) -> String {
        match (self.cube.as_str(), self.output) {
            ("", _) => "with the state of the server".to_owned(),
            (cube, false) => format!("with the state of the server and of {cube}"),
            (cube, true) => format!("with the state of the server, of {cube} and its output"),
        }
    }
}

/// Takes the suggested order out of an answer.
fn split(text: &str) -> (String, Option<Order>) {
    let mut proposal = None;
    let mut lines = Vec::new();
    for line in text.lines() {
        let bare = line.trim().trim_matches(['`', '*']);
        let Some(order) = bare.strip_prefix("PROPOSAL:") else {
            lines.push(line);
            continue;
        };
        let order = order.trim().trim_matches(['`', '*']);
        let order = serde_json::from_str(order).ok();
        proposal = order.filter(may_suggest);
        if proposal.is_none() {
            lines.push("(It has suggested something that it may not suggest.)");
        }
    }
    (lines.join("\n").trim().to_owned(), proposal)
}

/// Nothing that deletes, cuts connections, or concerns keys, secrets and people.
fn may_suggest(order: &Order) -> bool {
    matches!(
        order,
        Order::StopCube { .. }
            | Order::RevertCube { .. }
            | Order::Allow { .. }
            | Order::Withdraw { .. }
            | Order::AllowInternet { .. }
            | Order::WithdrawInternet { .. }
            | Order::ConfineCube { .. }
            | Order::BackUp
            | Order::Care(CareOrder::CheckImages {} | CareOrder::InstallNewest { .. })
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_can_suggest_little() {
        let (text, order) = split(
            "It is refused.\nPROPOSAL: {\"order\":\"allow\",\"from\":\"a\",\"to\":\"b\",\"port\":\"80\"}",
        );
        assert_eq!(text, "It is refused.");
        assert!(matches!(order, Some(Order::Allow { .. })));
        let (_, order) = split("`PROPOSAL: {\"order\":\"backUp\"}`");
        assert_eq!(order, Some(Order::BackUp));
        for refused in [
            r#"{"order":"removeCube","cube":"a"}"#,
            r#"{"order":"forceEnd","cube":"a"}"#,
            r#"{"order":"releaseCube","cube":"a"}"#,
            r#"{"order":"runCommand","cube":"a","command":["id"],"seconds":"5"}"#,
            r#"{"order":"removeAccount","account":"a"}"#,
            "something else",
        ] {
            let (text, order) = split(&format!("a\nPROPOSAL: {refused}"));
            assert!(order.is_none(), "{refused}");
            assert!(text.contains("may not suggest"), "{refused}");
        }
    }
}
