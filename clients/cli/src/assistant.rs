//! Commands about the assistant, a language model that explains.

use qf_protocol::{Command, Order, ServerOrder};
use qf_types::Failure;

use crate::command::{Action, Draft, unknown};
use crate::upkeep::plain;
use crate::{read, terminal};

/// A model as it was written.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Model {
    address: String,
    name: String,
    certificate: Option<String>,
    own: bool,
}

/// Commands that begin with `qf assistant`.
pub fn assistant(words: &[&str]) -> Action {
    match words {
        ["answer"] => Action::Ask(Command::Assistant { data: false }),
        ["cancel"] => Action::Ask(Command::CancelAnswer),
        ["forget"] => Action::Ask(Command::ForgetAnswers),
        ["off"] => plain(Order::Server(ServerOrder::EndAssistant {})),
        ["ask", question, options @ ..] => ask(question, options),
        ["set", options @ ..] => match model(options) {
            Some(model) => Action::Change(Draft::SetAssistant(model)),
            None => Action::Refuse(
                "please say which one, for example: qf assistant set \
                 --address https://api.example.org/v1 --model large"
                    .to_owned(),
            ),
        },
        _ => unknown(),
    }
}

fn ask(question: &str, options: &[&str]) -> Action {
    let (cube, output) = match options {
        [] => ("", false),
        ["--cube", cube] => (*cube, false),
        ["--cube", cube, "--output"] => (*cube, true),
        _ => return unknown(),
    };
    Action::Ask(Command::Ask {
        question: question.to_owned(),
        cube: cube.to_owned(),
        output,
    })
}

fn model(mut options: &[&str]) -> Option<Model> {
    let mut model = Model::default();
    while !options.is_empty() {
        options = match options {
            ["--address", address, rest @ ..] => {
                model.address = (*address).to_owned();
                rest
            }
            ["--model", name, rest @ ..] => {
                model.name = (*name).to_owned();
                rest
            }
            ["--certificate", file, rest @ ..] => {
                model.certificate = Some((*file).to_owned());
                rest
            }
            ["--own", rest @ ..] => {
                model.own = true;
                rest
            }
            _ => return None,
        };
    }
    (!model.address.is_empty() && !model.name.is_empty()).then_some(model)
}

impl Model {
    /// The order. Asks for the key.
    pub fn complete(self) -> Result<Order, Failure> {
        let authority = match &self.certificate {
            Some(file) => read(file, "certificate of the service")?,
            None => String::new(),
        };
        let key = terminal::secret("Key for the service (empty: the one from before, or none): ")?;
        Ok(Order::Server(ServerOrder::SetAssistant {
            address: self.address,
            name: self.name,
            key,
            authority,
            own: self.own,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn questions_and_choices_are_understood() {
        let asked = assistant(&["ask", "why is web not reached", "--cube", "web", "--output"]);
        let Action::Ask(Command::Ask { cube, output, .. }) = asked else {
            panic!("no question");
        };
        assert!(cube == "web" && output);
        assert!(matches!(
            assistant(&["ask", "why", "--output"]),
            Action::Refuse(_)
        ));
        let set = ["set", "--address", "https://a/v1", "--model", "m", "--own"];
        assert!(matches!(assistant(&set), Action::Change(_)));
        assert!(matches!(assistant(&set[..3]), Action::Refuse(_)));
        assert!(matches!(assistant(&["off"]), Action::Change(_)));
    }
}
