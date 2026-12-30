//! Follows orders from the preview to the effect and tries to get around it.
#![allow(clippy::unwrap_used, clippy::panic)] // Helpers here are used by tests only.

mod support;

use std::time::{Duration, Instant};

use qf_audit::Step;
use qf_control::Control;
use qf_crypto::SigningKey;
use qf_protocol::{Command, Order, Reply, exit};
use qf_types::{ErrorCode, Failure};
use support::{NONCE, Server, succeeded};

const ALL: [&str; 3] = ["operation", "forced-end", "image-trust"];

fn stop() -> Order {
    Order::StopCube {
        cube: "web".to_owned(),
    }
}

fn start() -> Order {
    Order::StartCube {
        cube: "web".to_owned(),
        manifest: "{}".to_owned(),
        images: "/images".to_owned(),
    }
}

fn force() -> Order {
    Order::ForceEnd {
        cube: "web".to_owned(),
    }
}

#[test]
fn a_confirmed_order_takes_effect_once() {
    let server = Server::new(&ALL);
    let client = server.sign_in(&server.person).unwrap();
    client.activate("operation");
    let preview = client.preview(&start());
    assert!(preview.missing_role.is_none());
    assert!(
        server.calls().is_empty(),
        "a preview must not change anything"
    );
    let first = client.confirm(&preview, &start(), None);
    assert!(succeeded(&first));
    // The answer was lost and is asked for again.
    assert_eq!(client.confirm(&preview, &start(), None), first);
    assert_eq!(server.calls(), ["start web /images"]);
}

#[test]
fn without_an_active_role_nothing_happens() {
    let server = Server::new(&["operation"]);
    let client = server.sign_in(&server.person).unwrap();
    let preview = client.preview(&start());
    assert_eq!(preview.missing_role.as_deref(), Some("operation"));
    assert!(!succeeded(&client.confirm(&preview, &start(), None)));
    // A role this person does not hold cannot be activated.
    assert!(!succeeded(&client.activate("forced-end")));
    assert!(server.calls().is_empty());
    let entries = server.audit.entries.lock().unwrap();
    assert_eq!(entries.last().unwrap().step, Step::Refused);
}

#[test]
fn a_changed_situation_needs_a_new_look() {
    let server = Server::new(&ALL);
    let client = server.sign_in(&server.person).unwrap();
    client.activate("operation");
    let preview = client.preview(&stop());
    *server.helper.facts.lock().unwrap() = "Stop web-2".to_owned();
    assert!(!succeeded(&client.confirm(&preview, &stop(), None)));
    assert!(server.calls().is_empty());
    let preview = client.preview(&stop());
    // A key was withdrawn and accepted again: it reads the same, but is not.
    *server.helper.base.lock().unwrap() += 2;
    assert!(!succeeded(&client.confirm(&preview, &stop(), None)));
    assert!(server.calls().is_empty());
    let preview = client.preview(&stop());
    assert!(succeeded(&client.confirm(&preview, &stop(), None)));
}

#[test]
fn asking_what_became_of_an_order_never_carries_it_out() {
    let server = Server::new(&ALL);
    let client = server.sign_in(&server.person).unwrap();
    client.activate("operation");
    let preview = client.preview(&start());
    let ask = |client: &support::Client<'_>, name: &str| {
        client.ask(&Command::Order {
            order: name.to_owned(),
        })
    };
    assert!(!succeeded(&ask(&client, &preview.name)));
    assert!(server.calls().is_empty());
    let first = client.confirm(&preview, &start(), None);
    assert_eq!(ask(&client, &preview.name), first);
    assert_eq!(server.calls().len(), 1);
    for unknown in ["", "unknown"] {
        assert!(!succeeded(&ask(&client, unknown)));
    }
    // After a restart of the service only the audit still knows it.
    let mut later = Server::new(&ALL);
    later.audit = server.audit.clone();
    let accounts = Box::new(later.accounts.clone());
    later.control = Control::new(accounts, later.helper.clone(), later.audit.clone()).unwrap();
    let client = later.sign_in(&later.person).unwrap();
    let reply = ask(&client, &preview.name);
    assert!(matches!(reply, Reply::Result { code: 0, text } if text.contains("start-cube")));
    assert!(later.calls().is_empty());
    // The disk was full when the result was to be recorded.
    let is_result =
        |entry: &qf_audit::Entry| entry.order == preview.name && entry.step == Step::Done;
    let mut entries = later.audit.entries.lock().unwrap();
    entries.retain(|entry| !is_result(entry));
    drop(entries);
    let reply = ask(&client, &preview.name);
    assert!(matches!(reply, Reply::Result { code: 1, text } if text.contains("UNCLEAR")));
}

#[test]
fn an_order_about_to_take_effect_is_never_named_as_not_carried_out() {
    let server = Server::new(&ALL);
    let client = server.sign_in(&server.person).unwrap();
    client.activate("operation");
    let preview = client.preview(&start());
    let question = Command::Order {
        order: preview.name.clone(),
    };
    // The helper does not get to answer as long as this is held.
    let facts = server.helper.facts.lock().unwrap();
    std::thread::scope(|scope| {
        let confirmed = scope.spawn(|| client.confirm(&preview, &start(), None));
        let begun = Instant::now();
        let mut code = None;
        while code != Some(exit::RUNNING) && begun.elapsed() < Duration::from_secs(20) {
            if let Reply::Result { code: now, .. } = client.ask(&question) {
                code = Some(now);
            }
        }
        assert!(server.calls().is_empty());
        drop(facts);
        assert!(succeeded(&confirmed.join().unwrap()));
        assert_eq!(code, Some(exit::RUNNING));
    });
    // An order that is refused in the end is open again, not lost.
    let preview = client.preview(&stop());
    *server.helper.base.lock().unwrap() += 1;
    assert!(!succeeded(&client.confirm(&preview, &stop(), None)));
    let question = Command::Order {
        order: preview.name,
    };
    let reply = client.ask(&question);
    assert!(matches!(reply, Reply::Result { code: 1, text } if text.contains("not been carried")));
}

#[test]
fn signing_out_works_with_a_full_disk_and_names_the_gap() {
    let server = Server::new(&ALL);
    let client = server.sign_in(&server.person).unwrap();
    *server.audit.full.lock().unwrap() = true;
    let reply = client.ask(&Command::SignOut);
    assert!(matches!(reply, Reply::Result { code: 0, text } if text.contains("WARNING")));
    assert!(!succeeded(&client.ask(&Command::Account)));
}

#[test]
fn a_confirmation_fits_only_what_was_shown() {
    let server = Server::new(&ALL);
    let client = server.sign_in(&server.person).unwrap();
    client.activate("operation");
    client.activate("forced-end");
    let preview = client.preview(&stop());
    // Another order under the same preview.
    let reply = client.confirm(&preview, &force(), Some(&server.person));
    assert!(!succeeded(&reply));
    // Another text than the one shown.
    let mut other = preview.clone();
    other.text = "harmless".to_owned();
    assert!(!succeeded(&client.confirm(&other, &stop(), None)));
    // Somebody else's session.
    let second = server.sign_in(&server.person).unwrap();
    second.activate("operation");
    assert!(!succeeded(&second.confirm(&preview, &stop(), None)));
    assert!(server.calls().is_empty());
}

#[test]
fn losing_data_needs_the_personal_key_for_this_very_order() {
    let server = Server::new(&ALL);
    let client = server.sign_in(&server.person).unwrap();
    client.activate("forced-end");
    let preview = client.preview(&force());
    assert!(preview.needs_proof);
    let stranger = SigningKey::generate().unwrap();
    for key in [None, Some(&stranger)] {
        assert!(!succeeded(&client.confirm(&preview, &force(), key)));
    }
    assert!(server.calls().is_empty());
    let reply = client.confirm(&preview, &force(), Some(&server.person));
    assert!(succeeded(&reply));
    assert_eq!(server.calls(), ["force-end web"]);
}

#[test]
fn not_waiting_covers_what_was_shown_even_if_somebody_has_left() {
    let server = Server::new(&ALL);
    let client = server.sign_in(&server.person).unwrap();
    client.activate("forced-end");
    let order = Order::ForceUpdate {
        cube: Some("web".to_owned()),
    };
    let preview = client.preview(&order);
    // The helper gets what was shown and compares it itself.
    *server.helper.facts.lock().unwrap() = "nobody is connected".to_owned();
    assert!(!succeeded(&client.confirm(&preview, &order, None)));
    let reply = client.confirm(&preview, &order, Some(&server.person));
    assert!(succeeded(&reply));
    let expected = format!("update-force web for {}", preview.base);
    assert_eq!(server.calls(), [expected]);
}

#[test]
fn what_cannot_be_recorded_does_not_happen_unless_it_protects() {
    let server = Server::new(&ALL);
    let client = server.sign_in(&server.person).unwrap();
    client.activate("operation");
    let (starting, stopping) = (client.preview(&start()), client.preview(&stop()));
    *server.audit.full.lock().unwrap() = true;
    assert!(!succeeded(&client.confirm(&starting, &start(), None)));
    assert!(server.calls().is_empty());
    let reply = client.confirm(&stopping, &stop(), None);
    assert!(matches!(reply, Reply::Result { code: 0, text } if text.contains("WARNING")));
    assert_eq!(server.calls(), ["stop web"]);
    assert!(!succeeded(&client.activate("forced-end")));
    assert!(server.sign_in(&server.person).is_err());
}

#[test]
fn only_the_right_key_signs_in_and_only_for_as_long_as_the_account_exists() {
    let server = Server::new(&ALL);
    assert!(server.sign_in(&SigningKey::generate().unwrap()).is_err());
    let client = server.sign_in(&server.person).unwrap();
    assert!(succeeded(&client.ask(&Command::Account)));
    // A recorded message is worthless on another connection.
    let recorded = client.message(&Command::Account);
    assert!(succeeded(&server.control.answer(NONCE, &recorded)));
    assert!(!succeeded(&server.control.answer("another", &recorded)));
    let gone = Failure::new(ErrorCode::Denied, "there is no such account");
    *server.accounts.0.lock().unwrap() = Err(gone);
    // These words let the web interface show the sign-in again.
    let reply = client.ask(&Command::Account);
    assert!(matches!(reply, Reply::Result { code: 1, text } if text.contains("please sign in")));
}

#[test]
fn a_closed_session_stays_closed_and_takes_its_roles_along() {
    let server = Server::new(&ALL);
    let client = server.sign_in(&server.person).unwrap();
    client.activate("operation");
    assert!(succeeded(&client.ask(&Command::SignOut)));
    for _ in 0..2 {
        assert!(!succeeded(&client.ask(&Command::Account)));
    }
    let again = server.sign_in(&server.person).unwrap();
    assert!(again.preview(&stop()).missing_role.is_some());
}

#[test]
fn the_audit_names_everything_but_no_command_line() {
    let server = Server::new(&ALL);
    let client = server.sign_in(&server.person).unwrap();
    client.activate("operation");
    let preview = client.preview(&start());
    client.confirm(&preview, &start(), None);
    let entries = server.audit.entries.lock().unwrap();
    let steps: Vec<(&str, Step)> = entries
        .iter()
        .map(|entry| (entry.action.as_str(), entry.step))
        .collect();
    let expected = [
        ("service-start", Step::Done),
        ("sign-in", Step::Done),
        ("activate-role", Step::Done),
        ("start-cube", Step::Confirmed),
        ("start-cube", Step::Done),
    ];
    assert_eq!(steps, expected);
    assert!(entries.iter().all(|entry| !entry.detail.contains("secret")));
}

#[test]
fn an_order_without_a_known_end_is_marked_after_a_restart() {
    let server = Server::new(&ALL);
    let client = server.sign_in(&server.person).unwrap();
    client.activate("operation");
    let preview = client.preview(&start());
    client.confirm(&preview, &start(), None);
    // The service ended before it could record the result.
    server.audit.entries.lock().unwrap().pop();
    let accounts = Box::new(server.accounts.clone());
    Control::new(accounts, server.helper.clone(), server.audit.clone()).unwrap();
    let entries = server.audit.entries.lock().unwrap();
    let unclear = &entries[entries.len() - 2];
    assert_eq!(unclear.step, Step::Unclear);
    assert_eq!(unclear.target, "cube web");
}

#[test]
fn a_state_that_cannot_be_confirmed_is_named_as_the_reason() {
    let server = Server::new(&ALL);
    let client = server.sign_in(&server.person).unwrap();
    let old = Failure::new(ErrorCode::Stale, "a backup was restored");
    *server.accounts.0.lock().unwrap() = Err(old);
    assert!(!succeeded(&client.ask(&Command::Account)));
    let refusal = server.sign_in(&server.person).err().unwrap();
    assert!(matches!(refusal, Reply::Result { code: 1, text } if text.contains("backup")));
}
