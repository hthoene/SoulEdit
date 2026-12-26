//! What SoulEdit remembers about each player and the console.

mod binding;
mod clipboards;
mod presets;
mod selection;
mod store;

use std::collections::BTreeMap;
use std::sync::{Arc, Weak};

use serde::{Deserialize, Serialize};
use souledit_core::clipboard::{ClipFile, Clipboard, Filter, HeldClipboard};
use souledit_core::common::pos::{BlockBox, BlockPos};
use souledit_core::common::slant::Pose;
use souledit_core::common::tables::Tables;
use souledit_core::parse::Context;
use souledit_core::snapshot::Snapshot;
use soulkit::message::Message;

use crate::Command;
use crate::global_mask::GlobalMasks;
use crate::global_transform::GlobalTransform;
use crate::selection::Distribution;

use clipboards::{StoredMore, StoredPose};

pub use binding::{Aim, Binding, Grip, Loaded, Points, Preset, Preview, Scroll};
pub use clipboards::{Clipboards, FromFile, Pick, Shelved, Stamp};
pub use presets::SharedPresets;
pub use selection::{Selections, Which, explain as explain_selection};
pub use soulkit::command::Sender;
pub use store::{AsksPlugin, History, Ledger, Saving, Sessions, Slot, name_of, read_uuid, uuid};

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
    /// Whether protected areas do not hold up edits, as `//wea` has switched it; `None` as the
    /// permission says.
    #[serde(skip)]
    pub passes_regions: Option<bool>,
    /// Whether neighbours of edited blocks react; `None` as the settings say.
    pub neighbors: Option<bool>,
    /// The change limit the player has set; `None` for that of the groups.
    pub change_limit: Option<u64>,
    /// The masks all edits have to match.
    pub global_masks: GlobalMasks,
    /// The transform that all edits go through.
    pub global_transform: Option<GlobalTransform>,
    /// The id of the world commands work in; `None` for the player's own.
    pub world: Option<String>,
    /// What is selected in each world.
    pub selections: Selections,
    /// The brushes and tools, by the ids of the items they are bound to.
    pub bindings: BTreeMap<String, Binding>,
    /// Brushes that were saved, by their names.
    pub presets: BTreeMap<String, Preset>,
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
    /// What was copied or loaded last and how it is turned.
    #[serde(skip)]
    clipboards: Option<Clipboards>,
    /// Where the first one lies on disk, as the file of the session says.
    #[serde(rename = "clipboard", skip_serializing_if = "Option::is_none")]
    stored: Option<StoredClipboard>,
    /// What there is besides it.
    #[serde(rename = "more-clipboards", skip_serializing_if = "Option::is_none")]
    stored_more: Option<StoredMore>,
    /// Items that go back to the player and could not be handed over yet, by their names.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub owed: BTreeMap<String, u64>,
    /// The time zone of the dates in `/snapshot`; `None` for that of the settings.
    pub time_zone: Option<String>,
    /// The name of the snapshot that `/restore` takes; `None` for the newest one.
    #[serde(skip)]
    pub snapshot: Option<String>,
    /// The snapshots that were listed last.
    #[serde(skip)]
    pub listed_snapshots: Option<ListedSnapshots>,
    /// The block that `/tool inspect` was asked about last.
    #[serde(skip)]
    pub inspected: Option<Inspected>,
}

impl Session {
    /// What was copied last, or the first of several clipboards. Perhaps the copy still runs; then
    /// it is over before the next edit of the session begins.
    pub fn clipboard(&self) -> Option<&HeldClipboard> {
        self.clipboards.as_ref().map(Clipboards::first)
    }

    /// All clipboards.
    pub const fn clipboards(&self) -> Option<&Clipboards> {
        self.clipboards.as_ref()
    }

    /// These items go to the player as soon as that is possible.
    pub fn owe(&mut self, items: impl IntoIterator<Item = (String, u64)>) {
        for (item, count) in items {
            let owed = self.owed.entry(item).or_default();
            *owed = owed.saturating_add(count);
        }
    }

    /// Whether there are such items.
    pub fn is_owed(&self) -> bool {
        !self.owed.is_empty()
    }

    /// Whether clicks with items other than the wands can do something.
    pub fn expects_clicks(&self) -> bool {
        self.pickaxe.is_on || !self.bindings.is_empty()
    }

    /// The names of the saved brushes, also of those `shared` by all.
    pub fn preset_names(&self, shared: &BTreeMap<String, Preset>) -> Vec<String> {
        let others = shared
            .keys()
            .filter(|name| !self.presets.contains_key(*name));
        self.presets.keys().chain(others).cloned().collect()
    }

    /// The brush that a click with this grip uses.
    pub fn brush(&self, grip: &Grip) -> Option<&Binding> {
        let binding = self.bindings.get(&grip.item)?;
        Some(binding.side(grip.is_secondary))
    }

    /// As [`brush`](Self::brush), to be changed.
    pub fn brush_mut(&mut self, grip: &Grip) -> Option<&mut Binding> {
        let binding = self.bindings.get_mut(&grip.item)?;
        Some(binding.side_mut(grip.is_secondary))
    }

    /// Whether the mouse wheel changes a brush.
    pub fn expects_scrolling(&self) -> bool {
        let mut bindings = self.bindings.values();
        bindings.any(|whole| whole.side(whole.is_secondary_set).scroll != Scroll::None)
    }

    /// Whether a brush shows what its next click does.
    pub fn expects_previews(&self) -> bool {
        self.bindings.values().any(shows_preview)
    }

    /// Replaces all clipboards by a copy. Edits that use the old ones keep them.
    pub fn set_clipboard(&mut self, clipboard: Option<HeldClipboard>) {
        self.clipboards = clipboard.map(|held| Clipboards::one(held, None));
    }

    /// Replaces all clipboards.
    pub fn set_clipboards(&mut self, clipboards: Option<Clipboards>) {
        self.clipboards = clipboards;
    }

    /// Turns or mirrors all clipboards; `false` if there are none.
    pub fn turn_clipboards(&mut self, further: Pose) -> bool {
        let all = self.clipboards.as_mut();
        all.map(|all| all.turn(further)).is_some()
    }

    /// Notes where the clipboard lies on disk, for the file of the session, and answers this file.
    /// Nothing is noted if not all of it is there.
    fn note_clipboard(&mut self) -> Option<Arc<ClipFile>> {
        (self.stored, self.stored_more) = (None, None);
        let all = self.clipboards.as_ref()?;
        let held = all.first();
        let file = Arc::clone(held.clipboard.content().ok()?.file()?);
        self.stored = Some(StoredClipboard {
            file: file.name().to_owned(),
            pose: StoredPose::of(&held.pose),
            schematic: all.key().map(str::to_owned),
        });
        self.stored_more = StoredMore::of(all);
        Some(file)
    }

    /// Takes a clipboard that was read from disk, turned as the file of the session says, and what
    /// there was besides it.
    fn take_stored(
        &mut self,
        clipboard: Clipboard,
        stored: &StoredClipboard,
        more: Option<StoredMore>,
    ) {
        let Some(pose) = stored.pose.read() else {
            return;
        };
        let clipboard = Arc::new(clipboard);
        let first = HeldClipboard { clipboard, pose };
        let first = Clipboards::one(first, stored.schematic.clone());
        self.clipboards = Some(match more {
            Some(more) => more.behind(first),
            None => first,
        });
    }

    /// The key of the schematic that the first clipboard comes from.
    pub fn schematic(&self) -> Option<&str> {
        self.clipboards.as_ref()?.key()
    }

    /// The schematic with one key has got another one.
    pub fn move_schematic(&mut self, from: &str, to: String) {
        if let Some(all) = &mut self.clipboards {
            all.rename(from, to);
        }
    }

    /// Where commands build that build "where you are", for somebody who stands at `position`.
    pub fn place(&self, world: &str, position: Option<BlockPos>) -> Result<BlockPos, Message> {
        let selections = &self.selections;
        let bounds = || Ok::<_, Message>(selections.shape(world)?.bounds());
        let at = match self.placement.anchor {
            Anchor::Player => position.ok_or_else(|| Message::new("common.needs-placement"))?,
            Anchor::Pos1 if selections.get(world).is_none() => {
                return Err(Message::new("common.selection.none"));
            }
            Anchor::Pos1 => {
                let first = selections.first(world);
                first.ok_or_else(|| Message::new("common.selection.no-first"))?
            }
            Anchor::Min => bounds()?.min(),
            Anchor::Max => bounds()?.max(),
            Anchor::Center => {
                let (min, max) = (bounds()?.min(), bounds()?.max());
                BlockPos::new(
                    i32::midpoint(min.x, max.x),
                    i32::midpoint(min.y, max.y),
                    i32::midpoint(min.z, max.z),
                )
            }
            Anchor::World => BlockPos::new(0, 0, 0),
            Anchor::Here([x, y, z]) => BlockPos::new(x, y, z),
        };
        Ok(at.offset(self.placement.offset))
    }

    /// What the patterns and masks of an edit in `world` refer to, for somebody who stands at
    /// `position`.
    pub fn context(
        &self,
        tables: &Tables,
        world: &str,
        position: Option<BlockPos>,
        seed: u64,
    ) -> Context {
        let selection = self.selections.shape(world).ok();
        let area = selection.as_ref().map_or_else(
            || BlockBox::new(BlockPos::new(0, 0, 0), BlockPos::new(0, 0, 0)),
            |shape| shape.bounds(),
        );
        let (states, biomes) = (tables.states.clone(), tables.biomes.clone());
        let mut context = Context::new(states, biomes, area, seed);
        context.stamps = Some(Arc::default());
        context.entity_types = tables.entity_types.clone();
        context.placeable = Arc::clone(&tables.placeable);
        let clipboard = self.clipboard();
        let tile = clipboard.map(|held| held.tile(&tables.states, Filter::default()));
        context.captured.clipboard = tile.map(Arc::from);
        context.captured.selection.clone_from(&selection);
        context.selection = selection;
        context.origin = self.place(world, position).ok();
        context
    }
}

/// Whether the brush that the settings of an item are about shows what its next click does.
pub fn shows_preview(whole: &Binding) -> bool {
    whole.side(whole.is_secondary_set).preview != Preview::None
}

/// A list of snapshots as somebody has seen it.
#[derive(Clone, Debug)]
pub struct ListedSnapshots {
    /// The id of the world.
    pub world: String,
    /// The snapshots, in the order of their numbers.
    pub all: Arc<Vec<Snapshot>>,
}

/// A block that somebody wanted to know everything about.
#[derive(Clone, Debug)]
pub struct Inspected {
    /// The id of the world.
    pub world: String,
    /// The block.
    pub at: BlockPos,
    /// Alive as long as the answer is on its way.
    pub running: Weak<()>,
}

/// A clipboard on disk.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
struct StoredClipboard {
    /// The name of its file.
    file: String,
    #[serde(flatten)]
    pose: StoredPose,
    /// The key of the schematic it comes from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    schematic: Option<String>,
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
