//! `docs/reference.md`: written from the descriptions of everything, and compared with them.

use souledit_core::parse::Named;
use souledit_core::{mask, pattern};
use soulkit::message::Message;
use soulkit::testing::{Reference, code};

use crate::limits::Limit;
use crate::permissions::{BUILDER, EXTRA, builder};
use crate::placeholder::{self, LIMIT};
use crate::settings::Settings;
use crate::testing::ENGLISH;
use crate::{COMMANDS, biome, brush, chunk, clipboard, general, generation, history, navigation};
use crate::{Command, pickaxe, region, schematic, selection, snapshot, tool, utility};

/// The areas of [`COMMANDS`] in the order of the page.
const AREAS: [(&str, &[&Command]); 15] = [
    ("General", general::COMMANDS),
    ("Selection", selection::COMMANDS),
    ("Region", region::COMMANDS),
    ("Clipboard", clipboard::COMMANDS),
    ("Schematics", schematic::COMMANDS),
    ("Snapshots", snapshot::COMMANDS),
    ("History", history::COMMANDS),
    ("Generation", generation::COMMANDS),
    ("Brushes", brush::COMMANDS),
    ("Tools", tool::COMMANDS),
    ("Super pickaxe", pickaxe::COMMANDS),
    ("Utility", utility::COMMANDS),
    ("Biomes", biome::COMMANDS),
    ("Chunks", chunk::COMMANDS),
    ("Navigation", navigation::COMMANDS),
];

const ABOUT: &str = "\
Every command, permission, pattern, mask and setting of SoulEdit. How they work together is in
the [specification](specification.md).

`<name>` has to be typed, `[name]` can be left out, `[name=2]` counts as 2 then, and of `[name…]`
there can be several. Flags such as `-a` can stand anywhere, several together as `-ab`. What is
listed with one slash can also be typed with two.";

fn named<P>(page: &mut Reference<'_>, all: &[&Named<P>]) {
    let rows: Vec<_> = all
        .iter()
        .map(|named| {
            let forms: Vec<_> = named
                .names
                .iter()
                .map(|name| code(&format!("{name}{}", named.usage)))
                .collect();
            let help = page.prose(&Message::new(named.text));
            [forms.join(", "), code(named.example), help]
        })
        .collect();
    page.table(["Form", "Example", "What it is"], rows);
}

#[test]
fn the_reference_is_up_to_date() {
    let listed: usize = AREAS.iter().map(|(_, commands)| commands.len()).sum();
    assert_eq!(listed, COMMANDS.concat().len(), "an area is missing");

    let mut page = Reference::new("Reference", ABOUT, &ENGLISH);
    for (title, commands) in AREAS {
        page.section(title, "");
        page.commands(commands.iter().copied());
    }
    page.section(
        "Patterns",
        "Besides these: blocks (`stone`, `oak_log[axis=x]`), lists of them (`stone,dirt`) with \
         shares (`70%stone,30%dirt`), and tags (`##wool`).",
    );
    named(&mut page, pattern::named::ALL);
    page.section(
        "Masks",
        "Besides these: blocks and tags as in patterns, `!` for what does not match, a comma for \
         \"or\" and a space for \"and\".",
    );
    named(&mut page, mask::named::ALL);
    page.section(
        "Permissions",
        "Operators have all of them by default, nobody else any. With a permission \
         plugin that knows wildcards, `souledit.*` and `souledit.<area>.*` give all below. `souledit.limit.<group>` gives the limits of a group \
         from the settings `[limits.<group>]`.",
    );
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    page.permissions(COMMANDS, EXTRA, "souledit", format!("{root}/crates"));
    let nodes: Vec<_> = builder().iter().map(|node| code(node)).collect();
    let nodes = nodes.join(", ");
    let about = "brings these. One that is denied to a player stays denied.";
    page.section(
        "For builders",
        &format!("{} {about}\n\n{nodes}", code(BUILDER)),
    );
    page.section(
        "Placeholders",
        "What other plugins show of a player, in a scoreboard for example, through Soulshale's \
         placeholder service. Numbers come without separators; a value is empty where nothing can \
         be said. Your own texts can have placeholders of other plugins, too: \
         [for server operators](for-operators.md#placeholders).",
    );
    let limits: Vec<_> = Limit::short_names().map(|name| code(&name)).collect();
    let limits = format!(
        "What holds for the player, -1 for no limit. `<limit>` is one of {}.",
        limits.join(", ")
    );
    let shown = |name: &str| code(&format!("%souledit_{name}%"));
    let rows = placeholder::ALL.iter().map(|one| {
        let about = one.about.to_owned();
        [shown(one.name), code(one.example), about]
    });
    let limits = [shown(&format!("{LIMIT}<limit>")), code("10000000"), limits];
    page.table(["Placeholder", "Example", "Value"], rows.chain([limits]));
    page.section(
        "Settings",
        "They are in `plugins/souledit/config.toml`; `/souledit reload` reads them again.",
    );
    page.settings::<Settings>();
    page.check(format!("{root}/docs/reference.md"));
}
