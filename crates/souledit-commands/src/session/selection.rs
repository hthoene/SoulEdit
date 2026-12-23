//! What a player has selected: one selection for each world.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use souledit_core::common::pos::{BlockBox, BlockPos};
use souledit_core::common::shape::Shape;

use crate::common::message::Message;

/// The selections of a session by the ids of their worlds.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Selections(BTreeMap<String, Selection>);

/// The points a player has set in a world.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Selection {
    first: Option<[i32; 3]>,
    second: Option<[i32; 3]>,
}

/// Which of the two positions a click or a command sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    /// Left click and `//pos1`.
    First,
    /// Right click and `//pos2`.
    Second,
}

impl Selections {
    /// The selection in a world, if there is any.
    pub fn get(&self, world: &str) -> Option<&Selection> {
        self.0.get(world)
    }

    /// The selection in a world, to change it.
    pub fn of(&mut self, world: &str) -> &mut Selection {
        self.0.entry(world.to_owned()).or_default()
    }

    /// The selected blocks of a world. The error says what is missing.
    pub fn shape(&self, world: &str) -> Result<Arc<dyn Shape>, Message> {
        let selection = self.get(world);
        let selection = selection.ok_or_else(|| Message::new("common.selection.none"))?;
        selection.shape()
    }
}

impl Selection {
    /// Sets a position; `false` if it was there already.
    pub fn set(&mut self, which: Which, at: BlockPos) -> bool {
        let place = match which {
            Which::First => &mut self.first,
            Which::Second => &mut self.second,
        };
        place.replace([at.x, at.y, at.z]) != Some([at.x, at.y, at.z])
    }

    /// The selected blocks. The error says what is missing.
    pub fn shape(&self) -> Result<Arc<dyn Shape>, Message> {
        let block = |[x, y, z]: [i32; 3]| BlockPos::new(x, y, z);
        match (self.first, self.second) {
            (Some(first), Some(second)) => Ok(Arc::new(BlockBox::new(block(first), block(second)))),
            (None, None) => Err(Message::new("common.selection.none")),
            (None, _) => Err(Message::new("common.selection.no-first")),
            (_, None) => Err(Message::new("common.selection.no-second")),
        }
    }
}
