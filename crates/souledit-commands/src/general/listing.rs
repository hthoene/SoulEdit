//! What `/patterns`, `/masks` and `/transforms` have in common. They show the lists the texts are
//! read with, so nothing has to be added here for a new one.

use souledit_core::foreign::{Entry, Kind as Added};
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
    ($kind:ident: $all:expr) => {
        impl Kind<SoulEdit> for $kind {
            type Value = String;

            fn parse(&self, text: &str, _: &dyn Caller<SoulEdit>) -> Result<String, Fault> {
                Ok(text.to_owned())
            }

            fn suggest(&self, caller: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
                for name in $all.iter().flat_map(|named| named.names) {
                    offers.add(name);
                }
                let context = caller.own().context.as_ref();
                let others = context.and_then(|context| context.foreign.as_ref());
                let others = others.zip($kind::KIND).into_iter();
                for (name, _) in others.flat_map(|(others, kind)| others.names.all(kind)) {
                    offers.add(&name);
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

impl PatternName {
    /// What it names.
    pub const KIND: Option<Added> = Some(Added::Pattern);
}

impl MaskName {
    /// What it names.
    pub const KIND: Option<Added> = Some(Added::Mask);
}

impl TransformName {
    /// Other plugins add none.
    pub const KIND: Option<Added> = None;
}

/// A pattern, mask or transform in the list.
struct Listed {
    /// The usual name first.
    names: Vec<String>,
    usage: String,
    /// What it does.
    text: Message,
    /// How it is typed, or `None` if only its plugin knows.
    example: Option<&'static str>,
}

impl Listed {
    fn ours<P>(named: &Named<P>) -> Self {
        Self {
            names: named.names.iter().map(|&name| name.to_owned()).collect(),
            usage: named.usage.to_owned(),
            text: Message::new(named.text),
            example: Some(named.example),
        }
    }

    fn of_plugin((name, entry): (String, &Entry)) -> Self {
        let text = Message::new("general.patterns.of-plugin");
        Self {
            // The other name is there too, or somebody who looks for it finds nothing.
            names: vec![name, format!("#{}:{}", entry.plugin(), entry.name())],
            usage: entry.usage().to_owned(),
            text: text.arg(entry.help()).arg(entry.plugin()),
            example: None,
        }
    }
}

/// Lists those with a part of a name, or tells all about the only one or the one with exactly this
/// name. `all` are ours; those of other plugins of this `kind` follow. `texts` are the title and what
/// is told if there is none.
pub fn list<P>(
    call: &Call<'_>,
    (kind, all): (Option<Added>, &[&Named<P>]),
    (title, unknown): (&'static str, &'static str),
    typed: Option<&str>,
    number: Option<usize>,
) -> Answer {
    let part = typed.unwrap_or_default().to_ascii_lowercase();
    let context = call.context().ok();
    let others = context.and_then(|context| context.foreign.as_ref());
    let others = others.zip(kind).into_iter();
    let others = others.flat_map(|(others, kind)| others.names.all(kind));
    let all = all.iter().map(|named| Listed::ours(named));
    let all = all.chain(others.map(Listed::of_plugin));
    let is_meant = |listed: &Listed| listed.names.iter().any(|name| name.contains(&*part));
    let mut found: Vec<Listed> = all.filter(is_meant).collect();
    let exact = |listed: &Listed| listed.names.contains(&part);
    if let Some(exact) = found.iter().position(exact) {
        found = vec![found.swap_remove(exact)];
    }
    let command = call.command.typed();
    let lines = match (&*found, typed) {
        ([], _) => return Err(Fault::all(&part, Message::new(unknown).arg(&*part)).into()),
        ([one], Some(_)) => details(one),
        _ => {
            let title = Message::new(title).arg(found.len()).tone(Tone::Neutral);
            let again = format!("{command} {part}");
            page(title, &found, number, again.trim_end(), |listed| {
                let name = listed.names.first().map_or("", String::as_str);
                let form = form(name, listed).click(Click::Run(format!("{command} {name}")));
                Message::new("common.help.line")
                    .arg(form)
                    .arg(listed.text.clone())
                    .tone(Tone::Neutral)
            })?
        }
    };
    Ok(Outcome::Reply(lines))
}

/// Everything about one of them. A click takes the example into the clipboard.
fn details(listed: &Listed) -> Vec<Message> {
    let mut names: Vec<_> = listed.names.iter().collect();
    names.dedup();
    let forms = names.into_iter().map(|name| form(name, listed));
    let text = listed.text.clone().tone(Tone::Quiet);
    let example = listed.example.map(|example| {
        let example = Message::text(example)
            .tone(Tone::Accent)
            .click(Click::Copy(example.to_owned()));
        let example = Message::new("general.patterns.example").arg(example);
        example.tone(Tone::Quiet)
    });
    forms.chain([text]).chain(example).collect()
}

/// How it is typed.
fn form(name: &str, listed: &Listed) -> Message {
    Message::text(format!("{name}{}", listed.usage)).tone(Tone::Accent)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use souledit_core::foreign::{Ask, Filled, Kind, NoAnswer, Offer, Offers, Request};
    use souledit_core::{mask, pattern, transform};

    use crate::testing::Server;

    /// A plugin whose patterns take no arguments.
    #[derive(Debug)]
    struct Strict;

    impl Ask for Strict {
        fn check(&self, _: Kind, _: &str, arguments: &[String]) -> Result<(), NoAnswer> {
            if arguments.is_empty() {
                return Ok(());
            }
            Err(NoAnswer::Said("No arguments, please.".to_owned()))
        }

        fn fill(&self, _: &Request<'_>) -> Result<Filled, NoAnswer> {
            Err(NoAnswer::Busy)
        }

        fn matching(&self, _: &Request<'_>) -> Result<Vec<u8>, NoAnswer> {
            Err(NoAnswer::Busy)
        }
    }

    #[test]
    fn those_of_other_plugins_stand_behind_ours_until_their_plugin_goes() {
        let server = Server::new("foreign-patterns");
        let offer = |name: &str| Offer {
            name: name.to_owned(),
            usage: "[size]".to_owned(),
            help: "Holes.".to_owned(),
            ..Offer::default()
        };
        let ask: Arc<dyn Ask> = Arc::new(Strict);
        for plugin in ["my-terrain", "caverns"] {
            let offers = Offers {
                patterns: vec![offer("caves")],
                ..Offers::default()
            };
            let add = |names: &mut souledit_core::foreign::Names| names.add(plugin, &ask, offers);
            assert_eq!(server.state.change_others(add), []);
        }
        assert_eq!(
            server.type_line("/patterns #caves"),
            [
                "#caves[size]",
                "#my-terrain:caves[size]",
                "Holes. (my-terrain)"
            ]
        );
        assert_eq!(
            server.type_line("/patterns caverns"),
            ["#caverns:caves[size]", "Holes. (caverns)"]
        );
        assert!(server.type_line("/masks caves")[0].contains("/masks"));
        let wrong = server.type_line("//gmask #caves");
        assert!(wrong[0].contains("#caves"), "{wrong:?}");
        server.type_line("//pos1 0,0,0");
        server.type_line("//pos2 1,1,1");
        let wrong = server.type_line("//set #caves[1]").join(" ");
        assert!(
            wrong.contains("The plugin my-terrain says: No arguments, please."),
            "{wrong}"
        );
        server
            .state
            .change_others(|names| names.remove("my-terrain"));
        let server = server.again();
        assert_eq!(
            server.type_line("/patterns #caves")[1],
            "#caverns:caves[size]"
        );
        let gone = server.type_line("//set #my-terrain:caves").join(" ");
        assert!(
            gone.contains("The plugin my-terrain is not there any more."),
            "{gone}"
        );
    }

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
