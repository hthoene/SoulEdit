//! `/searchitem`: finds blocks and items by words of their id.

use std::collections::BTreeSet;

use soulkit::arguments;
use soulkit::command::{Required, Setting, Switch};
use soulkit::command::kind::{PAGE, Words};
use soulkit::command::page::page;
use soulkit::message::{Click, Message, Tone};

use crate::{Command, Outcome, Registry, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        blocks: bool = Switch('b'),
        items: bool = Switch('i'),
        page: Option<usize> = Setting('p', PAGE),
        text: String = Required(Words),
    }
}

pub const COMMAND: Command = Command::with(&["searchitem", "/search", "/l"], "souledit.search", |given, call| {
        let input = Input::read(given)?;
        let command = call.command;
        Ok(Outcome::Later(Box::new(move |host| {
            let mut ids = BTreeSet::new();
            if input.blocks || !input.items {
                ids.extend(host.ids(Registry::Blocks));
            }
            if input.items || !input.blocks {
                ids.extend(host.ids(Registry::Items));
            }
            let mut found: Vec<String> = ids.into_iter().collect();
            keep_with_words(&mut found, &input.text);
            let mut again = command.typed();
            for (flag, letter) in [(input.blocks, " -b"), (input.items, " -i")] {
                if flag {
                    again.push_str(letter);
                }
            }
            let again = format!("{again} {}", input.text);
            let title = Message::new("general.searchitem.found").arg(found.len());
            page(title, &found, input.page, &again, |id| {
                Message::text(id).click(Click::Copy(id.clone()))
            })
            .unwrap_or_else(|fault| vec![fault.what.tone(Tone::Error)])
        })))
    })
.text("general.searchitem")
.takes(Input::PARAMS);

/// Leaves only the ids that contain all words of a text, whatever their order. `_` counts as a
/// space.
pub fn keep_with_words(ids: &mut Vec<String>, text: &str) {
    let text = text.to_lowercase().replace('_', " ");
    let words: Vec<&str> = text.split_whitespace().collect();
    ids.retain(|id| {
        let id = id.replace('_', " ");
        words.iter().all(|word| id.contains(word))
    });
}

#[cfg(test)]
mod tests {
    use crate::testing::Server;

    #[test]
    fn all_words_have_to_occur() {
        let server = Server::new("search");
        assert_eq!(
            server.type_line("/searchitem Oak"),
            ["Found: 3", "minecraft:oak_boat", "minecraft:oak_log", "minecraft:oak_planks"]
        );
        assert_eq!(server.type_line("//l log oak -b"), ["Found: 1", "minecraft:oak_log"]);
        assert_eq!(server.type_line("//search oak_ -i").len(), 3);
        assert_eq!(server.type_line("//search oak -bi").len(), 4);
        assert_eq!(server.type_line("//search oak -p 2"), ["The last page is 1."]);
        assert_eq!(server.type_line("//search -b").len(), 3);
    }
}
