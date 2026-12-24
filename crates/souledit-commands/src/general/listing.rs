//! What `/patterns`, `/masks` and `/transforms` have in common. They show the lists the texts are
//! read with, so nothing has to be added here for a new one.

use souledit_core::parse::Named;
use souledit_core::{mask, pattern, transform};
use soulkit::command::kind::Rest;
use soulkit::command::page::page;
use soulkit::command::{Caller, Fault, Kind, Offers};
use soulkit::message::{Click, Message, Tone};

use crate::{Answer, Call, Outcome, SoulEdit};

/// The name of a pattern or a part of it.
#[derive(Clone, Copy, Debug)]
pub struct PatternName;

/// The name of a mask or a part of it.
#[derive(Clone, Copy, Debug)]
pub struct MaskName;

/// The name of a transform or a part of it.
#[derive(Clone, Copy, Debug)]
pub struct TransformName;

macro_rules! names {
    ($kind:ty: $all:expr) => {
        impl Kind<SoulEdit> for $kind {
            type Value = String;

            fn parse(&self, text: &str, _: &dyn Caller<SoulEdit>) -> Result<String, Fault> {
                Ok(text.to_owned())
            }

            fn suggest(&self, _: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
                for name in $all.iter().flat_map(|named| named.names) {
                    offers.add(name);
                }
            }

            fn explain(&self) -> Message {
                Message::new("common.kind.word")
            }

            /// The mask `{` is no bracket that has to be closed.
            fn rest(&self) -> Rest {
                Rest::ButFlags
            }
        }
    };
}

names!(PatternName: pattern::named::ALL);
names!(MaskName: mask::named::ALL);
names!(TransformName: transform::named::ALL);

/// Lists those with a part of a name, or tells all about the only one or the one with exactly this
/// name. `texts` are the title and what is told if there is none.
pub fn list<P>(
    call: &Call<'_>,
    all: &[&Named<P>],
    (title, unknown): (&'static str, &'static str),
    typed: Option<&str>,
    number: Option<usize>,
) -> Answer {
    let part = typed.unwrap_or_default().to_ascii_lowercase();
    let is_meant = |named: &&&Named<P>| named.names.iter().any(|name| name.contains(&*part));
    let mut found: Vec<&Named<P>> = all.iter().filter(is_meant).copied().collect();
    if let Some(exact) = found.iter().find(|named| named.names.contains(&&*part)) {
        found = vec![*exact];
    }
    let command = call.command.typed();
    let lines = match (&*found, typed) {
        ([], _) => return Err(Fault::all(&part, Message::new(unknown).arg(&*part)).into()),
        ([one], Some(_)) => details(one),
        _ => {
            let title = Message::new(title).arg(found.len()).tone(Tone::Neutral);
            let again = format!("{command} {part}");
            page(title, &found, number, again.trim_end(), |named| {
                let name = named.names.first().copied().unwrap_or_default();
                let form = form(name, named).click(Click::Run(format!("{command} {name}")));
                Message::new("common.help.line")
                    .arg(form)
                    .arg(Message::new(named.text))
                    .tone(Tone::Neutral)
            })?
        }
    };
    Ok(Outcome::Reply(lines))
}

/// Everything about one of them. A click takes the example into the clipboard.
fn details<P>(named: &Named<P>) -> Vec<Message> {
    let forms = named.names.iter().map(|name| form(name, named));
    let example = Message::text(named.example)
        .tone(Tone::Accent)
        .click(Click::Copy(named.example.to_owned()));
    let example = Message::new("general.patterns.example").arg(example);
    forms
        .chain([
            Message::new(named.text).tone(Tone::Quiet),
            example.tone(Tone::Quiet),
        ])
        .collect()
}

/// How it is typed.
fn form<P>(name: &str, named: &Named<P>) -> Message {
    Message::text(format!("{name}{}", named.usage)).tone(Tone::Accent)
}

#[cfg(test)]
mod tests {
    use souledit_core::{mask, pattern, transform};

    use crate::testing::Server;

    #[test]
    fn every_pattern_mask_and_transform_is_listed_with_an_example() {
        let server = Server::new("patterns");
        let pages = |command: &str, count: usize| -> Vec<String> {
            (1..=count.div_ceil(8))
                .flat_map(|page| server.type_line(&format!("{command} -p {page}")))
                .collect()
        };
        let patterns = pages("/patterns", pattern::named::ALL.len());
        let masks = pages("/masks", mask::named::ALL.len());
        let is_there = |lines: &[String], name: &str, usage: &str, example: &str, command: &str| {
            let form = format!("{name}{usage}");
            assert!(
                lines
                    .iter()
                    .any(|line| line.starts_with(&format!("{form} – "))),
                "{form}"
            );
            let details = server.type_line(&format!("{command} {name}"));
            assert_eq!(details[0], form);
            assert!(details.last().unwrap().ends_with(example), "{details:?}");
        };
        for named in pattern::named::ALL {
            is_there(
                &patterns,
                named.names[0],
                named.usage,
                named.example,
                "/patterns",
            );
        }
        let transforms = pages("/transforms", transform::named::ALL.len());
        for named in transform::named::ALL {
            is_there(
                &transforms,
                named.names[0],
                named.usage,
                named.example,
                "/transforms",
            );
        }
        for named in mask::named::ALL {
            is_there(&masks, named.names[0], named.usage, named.example, "/masks");
        }
    }

    #[test]
    fn a_part_of_a_name_is_enough() {
        let server = Server::new("masks");
        // `#light` is one of its own, `light` a part of several.
        assert!(server.type_line("/masks light").len() > 3);
        assert_eq!(server.type_line("/masks #light").len(), 3);
        assert_eq!(
            server.type_line("/patterns Voronoi")[0],
            "#voronoi[scale=10][pattern,pattern]"
        );
        assert!(server.type_line("/patterns nonsense")[0].contains("/patterns"));
    }
}
