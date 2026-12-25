//! The permissions that belong to no command.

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
