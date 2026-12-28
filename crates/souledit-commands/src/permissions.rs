//! The permissions that belong to no command, and the one that brings many others.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use soulkit::command::spec::all;

use crate::COMMANDS;

/// Whoever has it has all of [`builder`] that nobody has denied them.
pub const BUILDER: &str = "souledit.preset.builder";

/// Whoever has it pays for no edit.
pub const UNPAID: &str = "souledit.inventory.unrestricted";

/// Each with what it allows, for the server and the reference. A test finds those that are
/// missing here.
pub const EXTRA: &[(&str, &str)] = &[
    (
        "souledit.anyblock",
        "Placing the blocks of `blocks.disallowed`.",
    ),
    (
        "souledit.bypass.regions",
        "Edits, undo and redo outside the area a protection plugin allows.",
    ),
    (
        crate::brush::GLOBAL_PRESETS,
        "Saving and deleting brushes for everybody with `-g`.",
    ),
    ("souledit.cancel.others", "Cancelling the edits of others."),
    (
        "souledit.history.clear.others",
        "Deleting the history of others.",
    ),
    (
        "souledit.history.list.others",
        "Seeing the edits of others.",
    ),
    (
        "souledit.history.redo.others",
        "Repeating the edits of others.",
    ),
    (
        "souledit.history.undo.others",
        "Taking back the edits of others.",
    ),
    (
        UNPAID,
        "Edits that cost no items although `inventory.enable` is on.",
    ),
    (
        crate::limits::UNRESTRICTED,
        "No limits but those of the history.",
    ),
    (
        "souledit.limits.others",
        "Seeing the limits of others with `//limits`.",
    ),
    (
        "souledit.navigation.jumpto.wand",
        "Left clicks with the wand of `//wand -n`.",
    ),
    (
        "souledit.navigation.thru.wand",
        "Right clicks with the wand of `//wand -n`.",
    ),
    (
        "souledit.nbt",
        "Data of block entities in patterns, seeing it with `/tool info` and `//nbtinfo`, and what could run commands in files from the web.",
    ),
    (
        BUILDER,
        "Everything below [For builders](#for-builders) that is not denied to the player.",
    ),
    (
        "souledit.schematic.others",
        "Schematics in the folders of others with `schematics.per-player`.",
    ),
    (
        "souledit.schematic.overwrite",
        "Overwriting, moving and deleting the schematics of others.",
    ),
    (
        "souledit.superpickaxe.bedrock",
        "Breaking bedrock with the super pickaxe.",
    ),
    (
        "souledit.tool.cycler.any",
        "`/tool cycler` on blocks that `tools.cycler-blocks` does not name.",
    ),
    (
        crate::web::PERMISSION,
        "Loading schematics and images from the web addresses that `web.allowed-hosts` names.",
    ),
];

/// The areas of which [`BUILDER`] brings everything but [`NOT_FOR_BUILDERS`].
const BUILDER_AREAS: &[&str] = &[
    "biome",
    "brush",
    "clipboard",
    "generation",
    "navigation",
    "region",
    "selection",
    "tool",
    "utility",
];

/// What it brings besides.
const FOR_BUILDERS: &[&str] = &[
    "souledit.cancel",
    "souledit.confirm",
    "souledit.cui",
    "souledit.global-mask",
    "souledit.global-transform",
    "souledit.help",
    "souledit.history.clear",
    "souledit.history.redo",
    "souledit.history.undo",
    "souledit.limit",
    "souledit.limits",
    "souledit.placement",
    "souledit.schematic.delete",
    "souledit.schematic.formats",
    "souledit.schematic.list",
    "souledit.schematic.load",
    "souledit.schematic.save",
    "souledit.search",
    "souledit.superpickaxe",
    "souledit.superpickaxe.area",
    "souledit.superpickaxe.recursive",
    "souledit.version",
];

/// What concerns others, or lifts a limit of the operator.
const NOT_FOR_BUILDERS: &[&str] = &[
    "souledit.region.regen",
    crate::brush::GLOBAL_PRESETS,
    "souledit.tool.cycler.any",
    "souledit.tool.inspect",
];

/// All permissions there are.
fn every() -> BTreeSet<&'static str> {
    let commands = all(COMMANDS).map(|command| command.permission);
    commands
        .chain(EXTRA.iter().map(|(node, _)| *node))
        .collect()
}

/// What [`BUILDER`] brings, in alphabetical order.
pub fn builder() -> &'static [&'static str] {
    static NODES: LazyLock<Vec<&str>> = LazyLock::new(|| {
        let is_in = |node: &&str| {
            let area = node.split('.').nth(1).unwrap_or_default();
            let is_wanted = BUILDER_AREAS.contains(&area) || FOR_BUILDERS.contains(node);
            is_wanted && !NOT_FOR_BUILDERS.contains(node)
        };
        every().into_iter().filter(is_in).collect()
    });
    &NODES
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_preset_names_only_what_there_is_and_nothing_harmful() {
        let every = every();
        for node in FOR_BUILDERS.iter().chain(NOT_FOR_BUILDERS) {
            assert!(every.contains(node), "{node}");
        }
        for area in BUILDER_AREAS {
            let start = format!("souledit.{area}.");
            assert!(every.iter().any(|node| node.starts_with(&start)), "{area}");
        }
        let harmful = |node: &&&str| {
            let last = node.rsplit('.').next().unwrap_or_default();
            let parts = ["others", "global", "overwrite", "regen", "bedrock", "any"];
            let areas = ["chunk", "bypass", "inventory", "preset", "snapshot"];
            parts.contains(&last)
                || areas
                    .iter()
                    .any(|a| node.starts_with(&format!("souledit.{a}.")))
                || node.starts_with("souledit.limit.")
                || [
                    "souledit.fast",
                    "souledit.nbt",
                    "souledit.anyblock",
                    "souledit.web",
                ]
                .contains(*node)
        };
        assert_eq!(builder().iter().find(harmful), None);
        assert!(builder().contains(&"souledit.region.set"));
    }
}
