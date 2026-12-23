//! What the items of a player do.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use souledit_core::clipboard::HeldClipboard;
use souledit_core::common::context::Captured;
use souledit_core::common::marks::Marks;
use souledit_core::common::pos::BlockPos;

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
    /// What the view stops at.
    pub trace_mask: Option<String>,
    /// What was there when that was set. As `captured`.
    #[serde(skip)]
    pub trace_captured: Option<Captured>,
    /// How far the view reaches; `None` for as far as the settings allow.
    pub range: Option<u32>,
    /// What was there when the arguments were given. It does not outlive the server; what is there at the
    /// click counts then.
    #[serde(skip)]
    pub captured: Option<Captured>,
    /// What was in the clipboard when it was bound, for brushes that paste it. As `captured`.
    #[serde(skip)]
    pub clipboard: Option<HeldClipboard>,
    /// What it has done so far, for `#buffer` in its arguments.
    #[serde(skip)]
    pub marks: Arc<Marks>,
    /// Where was clicked, for brushes that need several clicks.
    #[serde(skip)]
    pub points: Points,
    /// The property of blocks that a tool changes.
    #[serde(skip)]
    pub property: Option<String>,
}

/// Places in a world, in the order they were clicked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Points {
    /// The id of the world.
    pub world: String,
    /// The blocks.
    pub at: Vec<BlockPos>,
}

impl Points {
    /// Those in a world; none if they lie in another one.
    pub fn of(&self, world: &str) -> &[BlockPos] {
        if self.world == world { &self.at } else { &[] }
    }
}
