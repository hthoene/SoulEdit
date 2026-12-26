//! The permissions that belong to no command, and the one that brings many others.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use soulkit::command::spec::all;

use crate::COMMANDS;
use crate::settings::Permissions;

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

/// What a player has to be given because of [`BUILDER`]; nothing without it. `set` tells what
/// somebody has decided on purpose: whatever is denied or allowed already is left as it is.
pub fn missing<E>(
    settings: &Permissions,
    set: impl Fn(&str) -> Result<Option<bool>, E>,
) -> Result<Vec<&'static str>, E> {
    let mut missing = Vec::new();
    if settings.is_off(BUILDER) || set(BUILDER)? != Some(true) {
        return Ok(missing);
    }
    for &node in builder() {
        if !settings.is_off(node) && set(node)?.is_none() {
            missing.push(node);
        }
    }
    Ok(missing)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn given(settings: &Permissions, set: &[(&str, bool)]) -> Vec<&'static str> {
        let find = |node: &str| set.iter().find(|(name, _)| *name == node).map(|set| set.1);
        missing(settings, |node| Ok::<_, ()>(find(node))).unwrap_or_default()
    }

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

    #[test]
    fn what_is_denied_or_off_stays_so() {
        let mut settings = Permissions::default();
        let (set, walls) = ("souledit.region.set", "souledit.region.walls");
        assert_eq!(given(&settings, &[]), [""; 0]);
        assert_eq!(given(&settings, &[(BUILDER, false)]), [""; 0]);
        assert_eq!(given(&settings, &[(BUILDER, true)]), builder());

        // A wildcard gives most already.
        let nodes = given(&settings, &[(BUILDER, true), (walls, false), (set, true)]);
        assert_eq!(nodes.len(), builder().len() - 2);
        assert!(!nodes.contains(&walls) && !nodes.contains(&set));

        settings.off = vec!["souledit.brush.*".to_owned()];
        let nodes = given(&settings, &[(BUILDER, true)]);
        assert!(nodes.contains(&set));
        assert!(!nodes.iter().any(|node| node.starts_with("souledit.brush")));
        settings.off = vec![BUILDER.to_owned()];
        assert_eq!(given(&settings, &[(BUILDER, true)]), [""; 0]);
    }

    #[test]
    fn without_an_answer_nothing_is_given() {
        let set = |node: &str| match node {
            BUILDER => Ok(Some(true)),
            "souledit.region.walls" => Err("the permission plugin fails"),
            _ => Ok(None),
        };
        assert!(missing(&Permissions::default(), set).is_err());
    }
}
