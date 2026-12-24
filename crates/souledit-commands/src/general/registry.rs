//! `//registry`: finds ids of anything the server has a list of.

use soulkit::arguments;
use soulkit::command::kind::{PAGE, Words};
use soulkit::command::page::page;
use soulkit::command::{Caller, Fault, Kind, Offers, Optional, Required, Setting};
use soulkit::message::{Click, Message, Tone};

use super::searchitem::keep_with_words;
use crate::{Command, Outcome, SoulEdit};

/// What stands behind the name of a registry for its tags.
const TAGS: &str = "_tag";

/// Those that are offered. The server does not tell which it has; others work too.
const OFFERED: &[&str] = &[
    "block",
    "block_tag",
    "item",
    "item_tag",
    "biome",
    "biome_tag",
    "entity_type",
    "entity_type_tag",
    "fluid",
    "fluid_tag",
    "block_entity_type",
    "damage_type",
    "dimension_type",
    "enchantment",
    "game_event",
    "menu",
    "mob_effect",
    "painting_variant",
    "particle_type",
    "potion",
    "sound_event",
    "structure",
    "villager_profession",
    "villager_type",
];

/// The name of a registry, with `_tag` behind it for its tags.
#[derive(Debug)]
struct RegistryName;

impl Kind<SoulEdit> for RegistryName {
    type Value = String;

    /// Which there are only the server knows, and not on the tick.
    fn parse(&self, text: &str, _: &dyn Caller<SoulEdit>) -> Result<String, Fault> {
        Ok(text.to_lowercase())
    }

    fn suggest(&self, _: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
        for name in OFFERED {
            offers.add(name);
        }
    }

    fn explain(&self) -> Message {
        Message::new("general.registry.kind")
    }
}

arguments! {
    struct Input for SoulEdit {
        registry: String = Required(RegistryName),
        page: Option<usize> = Setting('p', PAGE),
        text: Option<String> = Optional(Words),
    }
}

pub const COMMAND: Command = Command::with(&["/registry"], "souledit.registry", |given, call| {
        let input = Input::read(given)?;
        let command = call.command;
        Ok(Outcome::Later(Box::new(move |host| {
            let name = &*input.registry;
            let (of, tags) = match name.strip_suffix(TAGS) {
                Some(of) => (of, true),
                None => (name, false),
            };
            let ids = if of.contains(':') {
                host.registry(of, tags)
            } else {
                // Biomes and the like are in a folder of their own.
                let in_game = host.registry(&format!("minecraft:{of}"), tags);
                in_game.or_else(|| host.registry(&format!("minecraft:worldgen/{of}"), tags))
            };
            let Some(mut ids) = ids else {
                let unknown = Message::new("general.registry.unknown").arg(name);
                return vec![unknown.tone(Tone::Error)];
            };
            let text = input.text.unwrap_or_default();
            keep_with_words(&mut ids, &text);
            ids.sort_unstable();
            let again = format!("{} {name} {text}", command.typed());
            let title = Message::new("general.registry.found").arg(name).arg(ids.len());
            page(title, &ids, input.page, again.trim_end(), |id| {
                Message::text(id).click(Click::Copy(id.clone()))
            })
            .unwrap_or_else(|fault| vec![fault.what.tone(Tone::Error)])
        })))
    })
.text("general.registry")
.takes(Input::PARAMS);

#[cfg(test)]
mod tests {
    use crate::testing::Server;

    #[test]
    fn finds_ids_by_all_of_their_words() {
        let server = Server::new("registry");
        assert_eq!(
            server.type_line("//registry block"),
            [
                "block: 3",
                "minecraft:oak_log",
                "minecraft:oak_planks",
                "minecraft:stone",
            ]
        );
        for line in [
            "//registry block Log oak",
            "//registry minecraft:block oak_log",
        ] {
            assert_eq!(server.type_line(line)[1..], ["minecraft:oak_log"], "{line}");
        }
        assert_eq!(server.type_line("//registry block oak -p 2"), ["The last page is 1."]);
        let tags = server.type_line("//registry block_tag");
        assert_eq!(tags, ["block_tag: 1", "minecraft:logs"]);
        let biomes = server.type_line("//registry biome plains");
        assert_eq!(biomes, ["biome: 1", "minecraft:plains"]);
        let unknown = server.type_line("//registry blok");
        assert_eq!(unknown, ["The server has no registry blok."]);
    }
}
