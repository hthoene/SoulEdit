//! `/biomelist`: lists the biomes of the server.

use soulkit::arguments;
use soulkit::command::kind::{PAGE, Words};
use soulkit::command::page::page;
use soulkit::command::{Optional, Setting};
use soulkit::message::{Click, Message};

use crate::{Command, Outcome, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        page: Option<usize> = Setting('p', PAGE),
        filter: Option<String> = Optional(Words),
    }
}

pub const COMMAND: Command = Command::with(&["biomelist", "biomels"], "souledit.biome.list", |given, call| {
        let input = Input::read(given)?;
        let filter = input.filter.unwrap_or_default();
        let text = filter.to_lowercase().replace('_', " ");
        let words: Vec<&str> = text.split_whitespace().collect();
        let is_meant = |name: &&str| {
            let name = name.replace('_', " ");
            words.iter().all(|word| name.contains(word))
        };
        let names = call.context()?.biomes.names().iter().map(|name| &**name);
        let mut found: Vec<&str> = names.filter(is_meant).collect();
        found.sort_unstable();
        let again = format!("{} {filter}", call.command.typed());
        let title = Message::new("biome.biomelist.found").arg(found.len());
        let lines = page(title, &found, input.page, again.trim_end(), |&name| {
            Message::text(name).click(Click::Copy(name.to_owned()))
        })?;
        Ok(Outcome::Reply(lines))
    })
.text("biome.biomelist")
.takes(Input::PARAMS);
