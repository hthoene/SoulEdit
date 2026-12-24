//! What the items of a player do.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use souledit_core::clipboard::HeldClipboard;
use souledit_core::common::context::Captured;
use souledit_core::common::marks::Marks;
use souledit_core::common::pos::BlockPos;
use souledit_core::common::shape::Outline;
use souledit_core::common::state::Direction;
use souledit_core::op::Builds;
use souledit_core::relief::Relief;

use super::Clipboards;

/// A brush or tool on a kind of item. Its texts are read again at every click, so that each one has its
/// own random choices and follows changed limits.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Binding {
    /// The first name of the brush or tool.
    pub brush: String,
    /// Its arguments as typed.
    pub line: String,
    /// Which blocks it may change.
    pub mask: Option<String>,
    /// What was there when the mask was set. As `captured`.
    #[serde(skip)]
    pub mask_captured: Option<Captured>,
    /// Which blocks it may place.
    pub source_mask: Option<String>,
    /// What was there when that was set. As `captured`.
    #[serde(skip)]
    pub source_captured: Option<Captured>,
    /// Where and how its blocks are placed.
    pub transform: Option<String>,
    /// What was there when that was set. As `captured`.
    #[serde(skip)]
    pub transform_captured: Option<Captured>,
    /// What the view stops at.
    pub trace_mask: Option<String>,
    /// What was there when that was set. As `captured`.
    #[serde(skip)]
    pub trace_captured: Option<Captured>,
    /// How far the view reaches; `None` for as far as the settings allow.
    pub range: Option<u32>,
    /// Which place a view means.
    pub target: Aim,
    /// So many blocks above that it works.
    pub target_offset: i32,
    /// What the mouse wheel changes.
    pub scroll: Scroll,
    /// What its player sees of the next click before it.
    pub preview: Preview,
    /// What the random choices of the next click are made of, once somebody has asked before it.
    #[serde(skip)]
    pub seed: Option<u64>,
    /// What was there when the arguments were given. It does not outlive the server; what is there at the
    /// click counts then.
    #[serde(skip)]
    pub captured: Option<Captured>,
    /// What was in the clipboards when it was bound, for brushes and
    /// patterns that paste them. As `captured`.
    #[serde(skip)]
    pub clipboards: Option<Clipboards>,
    /// The builds from files that its patterns place, once they are read. As `captured`.
    #[serde(skip)]
    pub builds: Builds,
    /// What it has done so far, for `#buffer` in its arguments.
    #[serde(skip)]
    pub marks: Arc<Marks>,
    /// What it has read from files or from the world. As `captured`.
    #[serde(skip)]
    pub loaded: Option<Loaded>,
    /// The schematics that the mouse wheel goes through. As `captured`.
    #[serde(skip)]
    pub choices: Option<Loaded>,
    /// Where was clicked, for brushes that need several clicks.
    #[serde(skip)]
    pub points: Points,
    /// The property of blocks that a tool changes.
    #[serde(skip)]
    pub property: Option<String>,
    /// What a left click does, if that is a brush of its own.
    pub secondary: Option<Box<Binding>>,
    /// Whether the settings of the held brush are about that one.
    pub is_secondary_set: bool,
}

/// A saved brush.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Preset {
    /// The brushes of both buttons.
    #[serde(flatten)]
    pub binding: Binding,
    /// When it was saved, in milliseconds since 1970; 0 if nobody knows.
    pub saved_ms: u64,
}

/// Which place a view means.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Aim {
    /// The block at its end.
    #[default]
    Block,
    /// A point straight ahead, the farther the higher the player looks.
    Pitch,
    /// A point straight ahead, as far as the player is above the ground.
    Height,
    /// The free place at the side that is looked at.
    Side,
}

/// What a player sees of the next click with a brush.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Preview {
    /// Nothing.
    #[default]
    None,
    /// The block it works at.
    Target,
    /// The blocks it changes.
    Blocks,
}

/// What the mouse wheel changes while a brush is in the hand.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Scroll {
    /// The slot, as always.
    #[default]
    None,
    /// The radius.
    Size,
    /// How far it reaches.
    Range,
    /// Which place the view means.
    Target,
    /// What is seen of the next click.
    Visual,
    /// The pattern, which becomes the next one of these.
    Pattern(Vec<String>),
    /// The mask, likewise.
    Mask(Vec<String>),
    /// Which schematic it pastes.
    Clipboard {
        /// The file or the folder.
        from: String,
        /// The one that was chosen last, by the name of its file.
        now: Option<String>,
    },
}

/// What a brush has read from elsewhere.
#[derive(Clone, Debug)]
pub enum Loaded {
    /// It is being read. The value tells this reading from later ones.
    Pending(Arc<()>),
    /// An image.
    Relief(Arc<Relief>),
    /// Schematics with the names of their files.
    Schematics(Arc<[(String, HeldClipboard)]>),
    /// An object, and where the player looked who copied it.
    Object(HeldClipboard, Direction),
}

impl Binding {
    /// The brush that a click uses, or the settings of the held brush are about.
    pub fn side_mut(&mut self, is_secondary: bool) -> &mut Self {
        if is_secondary && self.secondary.is_some() {
            return self.secondary.get_or_insert_default();
        }
        self
    }

    /// What it pastes was not chosen with the mouse wheel.
    pub fn forget_choice(&mut self) {
        if let Scroll::Clipboard { now, .. } = &mut self.scroll {
            *now = None;
        }
    }

    /// The same without what does not outlive the server anyway, some of which is large.
    #[must_use]
    pub fn to_save(&self) -> Self {
        let secondary = self.secondary.as_ref();
        Self {
            brush: self.brush.clone(),
            line: self.line.clone(),
            mask: self.mask.clone(),
            source_mask: self.source_mask.clone(),
            transform: self.transform.clone(),
            trace_mask: self.trace_mask.clone(),
            range: self.range,
            target: self.target,
            target_offset: self.target_offset,
            scroll: self.scroll.clone(),
            preview: self.preview,
            secondary: secondary.map(|side| Box::new(side.to_save())),
            is_secondary_set: self.is_secondary_set,
            ..Self::default()
        }
    }

    /// As [`side_mut`](Self::side_mut).
    pub fn side(&self, is_secondary: bool) -> &Self {
        match &self.secondary {
            Some(secondary) if is_secondary => secondary,
            _ => self,
        }
    }
}

/// Which brush of an item a click uses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grip {
    /// The id of the item.
    pub item: String,
    /// Whether it is that of the left click.
    pub is_secondary: bool,
}

/// Places in a world, in the order they were clicked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Points {
    /// The id of the world.
    pub world: String,
    /// The blocks.
    pub at: Vec<BlockPos>,
    /// The outlines that were clicked, for a brush that joins them.
    pub outlines: Vec<Arc<Outline>>,
}

impl Points {
    /// Those in a world; none if they lie in another one.
    pub fn of(&self, world: &str) -> &[BlockPos] {
        if self.world == world { &self.at } else { &[] }
    }

    /// The outlines in a world, likewise.
    pub fn outlines_of(&self, world: &str) -> &[Arc<Outline>] {
        if self.world == world {
            &self.outlines
        } else {
            &[]
        }
    }
}
