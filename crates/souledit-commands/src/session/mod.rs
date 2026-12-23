//! What SoulEdit remembers about each player and the console.

mod binding;
mod selection;
mod store;

use std::collections::BTreeMap;
use std::sync::{Arc, Weak};

use serde::{Deserialize, Serialize};
use souledit_core::clipboard::{Clipboard, Filter, HeldClipboard};
use souledit_core::common::pos::{BlockBox, BlockPos};
use souledit_core::parse::Context;

use crate::selection::Distribution;
use crate::{Command, Tables};

pub use binding::{Binding, Points};
pub use selection::{Selections, Which, explain as explain_selection};
pub use soulkit::command::Sender;
pub use store::{History, Sessions, Slot, uuid};

/// The state of one player or the console. A new part is a field here; what shall outlive the
/// server is saved by itself, the rest gets `#[serde(skip)]`.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Session {
    /// Where commands build that build "where you are".
    pub placement: Placement,
    /// Whether `//fast` is on.
    #[serde(skip)]
    pub fast: bool,
    /// Whether neighbours of edited blocks react; `None` as the settings say.
    pub neighbors: Option<bool>,
    /// The change limit the player has set; `None` for that of the groups.
    pub change_limit: Option<u64>,
    /// The id of the world commands work in; `None` for the player's own.
    pub world: Option<String>,
    /// What is selected in each world.
    pub selections: Selections,
    /// The brushes and tools, by the ids of the items they are bound to.
    pub bindings: BTreeMap<String, Binding>,
    /// Whether the item of the wand to move with works like any other.
    pub navigation_off: bool,
    /// The super pickaxe.
    #[serde(skip)]
    pub pickaxe: Pickaxe,
    /// The command that waits for `//confirm`.
    #[serde(skip)]
    pub waiting: Option<Waiting>,
    /// What `//distr` has found last.
    #[serde(skip)]
    pub distribution: Option<Arc<Distribution>>,
    /// What was copied last and how it is turned.
    #[serde(skip)]
    clipboard: Option<HeldClipboard>,
    /// The clipboard that came from a schematic, and where this is.
    #[serde(skip)]
    schematic: Option<(Weak<Clipboard>, String)>,
}

impl Session {
    /// What was copied last. Perhaps the copy still runs; then it is over before the next edit of
    /// the session begins.
    pub const fn clipboard(&self) -> Option<&HeldClipboard> {
        self.clipboard.as_ref()
    }

    /// Whether clicks with items other than the wands can do something.
    pub fn expects_clicks(&self) -> bool {
        self.pickaxe.is_on || !self.bindings.is_empty()
    }

    /// Replaces the clipboard. Edits that use the old one keep it.
    pub fn set_clipboard(&mut self, clipboard: Option<HeldClipboard>) {
        self.clipboard = clipboard;
    }

    /// Replaces the clipboard by the content of a schematic; `key` says of which.
    pub fn load_clipboard(&mut self, held: HeldClipboard, key: String) {
        self.schematic = Some((Arc::downgrade(&held.clipboard), key));
        self.clipboard = Some(held);
    }

    /// The key of the schematic that the clipboard comes from.
    pub fn schematic(&self) -> Option<&str> {
        let (loaded, key) = self.schematic.as_ref()?;
        let now = Arc::as_ptr(&self.clipboard.as_ref()?.clipboard);
        (loaded.as_ptr() == now).then_some(key)
    }

    /// The schematic with one key has got another one.
    pub fn move_schematic(&mut self, from: &str, to: String) {
        if let Some((_, key)) = &mut self.schematic
            && key == from
        {
            *key = to;
        }
    }

    /// What the patterns and masks of an edit in `world` refer to.
    pub fn context(&self, tables: &Tables, world: &str, seed: u64) -> Context {
        let selection = self.selections.shape(world).ok();
        let area = selection.as_ref().map_or_else(
            || BlockBox::new(BlockPos::new(0, 0, 0), BlockPos::new(0, 0, 0)),
            |shape| shape.bounds(),
        );
        let (states, biomes) = (tables.states.clone(), tables.biomes.clone());
        let mut context = Context::new(states, biomes, area, seed);
        context.entity_types = tables.entity_types.clone();
        let clipboard = self.clipboard.as_ref();
        let tile = clipboard.map(|held| held.tile(&tables.states, Filter::default()));
        context.captured.clipboard = tile.map(Arc::from);
        context.captured.selection.clone_from(&selection);
        context.selection = selection;
        context
    }
}

/// Where commands build that build "where you are".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct Placement {
    /// The point.
    pub anchor: Anchor,
    /// How far from it.
    pub offset: [i32; 3],
}

/// The point a placement counts from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Anchor {
    /// The block the player's feet are in.
    #[default]
    Player,
    /// The first position of the selection.
    Pos1,
    /// The lowest corner of the selection.
    Min,
    /// The highest corner of the selection.
    Max,
    /// The centre of the selection.
    Center,
    /// 0, 0, 0.
    World,
    /// The place where `/placement here` was typed.
    Here([i32; 3]),
}

/// What a left click with a pickaxe does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pickaxe {
    /// Whether it does so now.
    pub is_on: bool,
    /// What breaks.
    pub mode: PickaxeMode,
}

/// What a super pickaxe breaks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PickaxeMode {
    /// The block.
    #[default]
    Single,
    /// All blocks of its kind in a cube that reaches so far.
    Area(u32),
    /// Only the connected ones among those within this distance.
    Recursive(u32),
}

impl PickaxeMode {
    /// How far it reaches.
    pub const fn range(self) -> Option<u32> {
        match self {
            Self::Single => None,
            Self::Area(range) | Self::Recursive(range) => Some(range),
        }
    }
}

/// A command that waits for `//confirm`.
#[derive(Clone, Debug)]
pub struct Waiting {
    /// The command.
    pub command: &'static Command,
    /// Its arguments.
    pub line: String,
    /// Until when it can be confirmed, on the clock of the server.
    pub until_ms: u64,
}
