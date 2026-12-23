//! `/searchitem`: finds blocks and items by words of their id.

use std::collections::BTreeSet;

use crate::common::args::{Required, Setting, Switch, arguments};
use crate::common::kind::{PAGE, Words};
use crate::common::message::{Click, Message};
use crate::common::page::page;
use crate::{Command, Outcome, Registry, SenderKind};

arguments! {
    struct Input {
        blocks: bool = Switch('b'),
        items: bool = Switch('i'),
        page: Option<usize> = Setting('p', PAGE),
        text: String = Required(Words),
    }
}

pub const COMMAND: Command = Command {
    group: None,
    names: &["searchitem", "/search", "/l"],
    familiar: &[],
    permission: "souledit.search",
    sender: SenderKind::Any,
    text: "general.searchitem",
    params: Input::PARAMS,
    run: |given, call| {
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
            let text = input.text.to_lowercase().replace('_', " ");
            let words: Vec<&str> = text.split_whitespace().collect();
            ids.retain(|id| {
                let id = id.replace('_', " ");
                words.iter().all(|word| id.contains(word))
            });
            let found: Vec<String> = ids.into_iter().collect();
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
            .unwrap_or_else(|fault| vec![fault.what])
        })))
    },
};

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
