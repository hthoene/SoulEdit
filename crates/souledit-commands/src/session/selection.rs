//! The selection.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use souledit_core::common::pos::{BlockBox, BlockPos};
use souledit_core::common::shape::Shape;

use crate::common::message::Message;

/// Two corners in a world.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Selections {
    /// The id of the world.
    pub world: String,
    /// The first and the second position.
    pub corners: [Option<[i32; 3]>; 2],
}

impl Selections {
    /// The selected blocks in a world.
    pub fn shape(&self, world: &str) -> Result<Arc<dyn Shape>, Message> {
        let corners = if self.world == world {
            self.corners
                .map(|corner| corner.map(|[x, y, z]| BlockPos::new(x, y, z)))
        } else {
            [None; 2]
        };
        match corners {
            [Some(first), Some(second)] => Ok(Arc::new(BlockBox::new(first, second))),
            [Some(_), None] => Err(Message::new("common.selection.no-second")),
            [None, Some(_)] => Err(Message::new("common.selection.no-first")),
            [None, None] => Err(Message::new("common.selection.none")),
        }
    }
}
