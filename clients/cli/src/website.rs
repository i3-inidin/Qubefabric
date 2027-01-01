//! Commands about how websites treat their visitors.

use qf_protocol::{Order, SiteOrder};

use crate::command::{Action, Draft, unknown};
use crate::upkeep::plain;

const EXAMPLE: &str = "qf site change www.example.org --paths /api=api:8080 --login on";
const OPTIONS: [&str; 9] = [
    "--to",
    "--paths",
    "--from",
    "--login",
    "--upload",
    "--answer",
    "--silence",
    "--onward",
    "--strict",
];

/// Changes of a website and its visitors.
pub fn website(words: &[&str]) -> Action {
    match words {
        ["change", name, options @ ..] if !options.is_empty() => change(name, options),
        ["visitor", name, account, "--remove"] => plain(Order::Site(SiteOrder::RemoveVisitor {
            name: (*name).to_owned(),
            account: (*account).to_owned(),
        })),
        ["visitor", name, account] => {
            Action::Change(Draft::SetVisitor((*name).to_owned(), (*account).to_owned()))
        }
        _ => unknown(),
    }
}

fn change(name: &str, options: &[&str]) -> Action {
    let mut values: [Option<String>; 9] = Default::default();
    for pair in options.chunks(2) {
        let place = OPTIONS
            .iter()
            .position(|option| Some(option) == pair.first());
        match (place, pair) {
            (Some(place), [_, value]) if values[place].is_none() => {
                values[place] = Some((*value).to_owned());
            }
            _ => return Action::Refuse(format!("please give, for example:\n  {EXAMPLE}")),
        }
    }
    let [
        to,
        paths,
        from,
        login,
        upload,
        answer,
        silence,
        onward,
        strict,
    ] = values;
    plain(Order::Site(SiteOrder::ShapeSite {
        name: name.to_owned(),
        to,
        paths,
        from,
        login,
        upload,
        answer,
        silence,
        onward,
        strict,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_named_settings_are_changed() {
        let words = ["change", "a.example.org", "--upload", "20", "--from", ""];
        let Action::Change(Draft::Plain(Order::Site(SiteOrder::ShapeSite {
            upload,
            from,
            login,
            ..
        }))) = website(&words)
        else {
            panic!("not understood");
        };
        assert_eq!(upload.as_deref(), Some("20"));
        assert_eq!((from.as_deref(), login), (Some(""), None));
        for wrong in [
            &["change", "a.example.org"][..],
            &["change", "a.example.org", "--upload"],
            &["change", "a.example.org", "--size", "20"],
            &["visitor", "a.example.org"],
        ] {
            assert!(matches!(website(wrong), Action::Refuse(_)), "{wrong:?}");
        }
    }
}
