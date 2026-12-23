//! What snow, warmth and growth do to a surface: `/snow`, `/thaw` and `/green`.

use std::fmt::{self, Debug};
use std::sync::Arc;

use super::surface::highest;
use super::{ColumnOperation, Reach};
use crate::common::pos::{BlockBox, ChunkPos};
use crate::common::section::SectionContent;
use crate::common::shape::Shape;
use crate::common::state::{Block, Fact, StateId, StateSet, StateTable};
use crate::world::OldWorld;

/// Changes the highest block of each column of a shape and those right above and below it. Columns
/// in which something lies on that block outside of the shape stay as they are.
pub struct Weather {
    shape: Arc<dyn Shape>,
    /// What does not count as a block.
    open: StateSet,
    change: Box<Change>,
}

/// Turns the old blocks of a column into the new ones.
type Change = dyn Fn(Column) -> Column + Send + Sync;

/// The highest block of a column and its neighbours; `KEEP` for those that stay and for those
/// outside of the world.
#[derive(Clone, Copy)]
struct Column {
    above: StateId,
    top: StateId,
    below: StateId,
}

/// Nothing changes.
const SAME: Column = Column {
    above: StateId::KEEP,
    top: StateId::KEEP,
    below: StateId::KEEP,
};

/// The blocks that have to do with snow.
struct Snow {
    /// The states with 1 to 8 layers.
    layers: Vec<StateId>,
    block: StateId,
    ice: StateId,
    water: StateId,
    air: StateId,
}

impl Weather {
    /// Puts a layer of snow on every surface that can carry it, and turns still water into ice.
    /// With `stack`, snow gets another layer, and eight of them become a block. `None` if the
    /// server lacks one of these blocks.
    pub fn snow(shape: Arc<dyn Shape>, stack: bool, table: &Arc<StateTable>) -> Option<Self> {
        let snow = Snow::new(table)?;
        let carriers = carriers(table);
        let states = Arc::clone(table);
        let change = move |old: Column| {
            if old.top == snow.water {
                return Column {
                    top: snow.ice,
                    ..SAME
                };
            }
            if let Some(place) = snow.layers.iter().position(|&layer| layer == old.top) {
                let more = snow.layers.get(place + 1).copied();
                let top = if stack {
                    more.unwrap_or(snow.block)
                } else {
                    StateId::KEEP
                };
                return Column { top, ..SAME };
            }
            if old.above == StateId::KEEP || !carriers.contains(old.top) {
                return SAME;
            }
            Column {
                above: snow.layers[0],
                top: snowy(&states, old.top, true),
                ..SAME
            }
        };
        Some(Self {
            shape,
            open: table.with_fact(Fact::Air).clone(),
            change: Box::new(change),
        })
    }

    /// Takes the layers of snow off every surface and turns ice into water. `None` if the server
    /// lacks one of these blocks.
    pub fn thaw(shape: Arc<dyn Shape>, table: &Arc<StateTable>) -> Option<Self> {
        let snow = Snow::new(table)?;
        let states = Arc::clone(table);
        let change = move |old: Column| {
            if old.top == snow.ice {
                return Column {
                    top: snow.water,
                    ..SAME
                };
            }
            if !snow.layers.contains(&old.top) {
                return SAME;
            }
            Column {
                top: snow.air,
                below: snowy(&states, old.below, false),
                ..SAME
            }
        };
        Some(Self {
            shape,
            open: table.with_fact(Fact::Air).clone(),
            change: Box::new(change),
        })
    }

    /// Lets grass grow on dirt, with `coarse` also on coarse dirt. Plants and snow may lie on it,
    /// water not. `None` if the server lacks one of these blocks.
    pub fn green(shape: Arc<dyn Shape>, coarse: bool, table: &Arc<StateTable>) -> Option<Self> {
        let grass = named(table, "grass_block")?.default_state();
        let mut soil: StateSet = states_of(table, named(table, "dirt")?).collect();
        if coarse {
            soil.unite(&states_of(table, named(table, "coarse_dirt")?).collect());
        }
        let snow = ["snow", "snow_block", "powder_snow"];
        let snow = snow.into_iter().filter_map(|name| named(table, name));
        let snow: StateSet = snow.flat_map(|block| states_of(table, block)).collect();

        let mut firm = table.with_fact(Fact::Solid).clone();
        firm.unite(table.with_fact(Fact::Liquid));
        let mut open = table.all_but(&firm);
        // The game takes snow for solid.
        open.unite(&states_of(table, named(table, "snow")?).collect());

        let white = snowy(table, grass, true);
        let change = move |old: Column| {
            let top = if !soil.contains(old.top) {
                StateId::KEEP
            } else if snow.contains(old.above) {
                white
            } else {
                grass
            };
            Column { top, ..SAME }
        };
        Some(Self {
            shape,
            open,
            change: Box::new(change),
        })
    }
}

impl Snow {
    fn new(table: &StateTable) -> Option<Self> {
        let layer = named(table, "snow")?;
        let count = layer.property("layers")?;
        let layers = count
            .values()
            .map(|value| layer.with(layer.default_state(), count, value));
        let plain = |name| Some(named(table, name)?.default_state());
        Some(Self {
            layers: layers
                .collect::<Option<Vec<_>>>()
                .filter(|layers| !layers.is_empty())?,
            block: plain("snow_block")?,
            ice: plain("ice")?,
            water: plain("water")?,
            air: plain("air")?,
        })
    }
}

fn named<'a>(table: &'a StateTable, name: &str) -> Option<&'a Block> {
    table.find(name).map(|id| table.block(id))
}

fn states_of(table: &StateTable, block: &Block) -> impl Iterator<Item = StateId> {
    block.states().filter_map(|number| table.state(number))
}

/// The states on which snow stays: those with a full face on top and those the game names.
fn carriers(table: &StateTable) -> StateSet {
    let tagged = |tag: &str| {
        let blocks = table.tag(tag).unwrap_or_default().iter();
        blocks.map(|&id| table.block(id))
    };
    let mut carriers = table.with_fact(Fact::FullCube).clone();
    for (tag, half) in [("minecraft:slabs", "type"), ("minecraft:stairs", "half")] {
        for block in tagged(tag) {
            let Some(half) = block.property(half) else {
                continue;
            };
            let upper =
                states_of(table, block).filter(|&state| block.value(state, half) == Some("top"));
            carriers.unite(&upper.collect());
        }
    }
    for block in tagged("minecraft:support_override_snow_layer") {
        carriers.unite(&states_of(table, block).collect());
    }
    for block in tagged("minecraft:cannot_support_snow_layer") {
        carriers.subtract(&states_of(table, block).collect());
    }
    carriers
}

/// A block such as grass with or without snow on its sides; `KEEP` for others.
fn snowy(table: &StateTable, state: StateId, snowy: bool) -> StateId {
    let changed = table.block_of(state).and_then(|block| {
        let property = block.property("snowy")?;
        block.with(state, property, if snowy { "true" } else { "false" })
    });
    changed.unwrap_or(StateId::KEEP)
}

impl ColumnOperation for Weather {
    fn bounds(&self) -> BlockBox {
        let area = self.shape.bounds();
        BlockBox::new(area.min().offset([0, -1, 0]), area.max().offset([0, 1, 0]))
    }

    fn reach(&self) -> Reach {
        Reach::NONE
    }

    fn compute(&self, at: ChunkPos, old: &dyn OldWorld, new: &mut [SectionContent]) {
        let Some(first) = new.first().map(|section| section.y) else {
            return;
        };
        let tops = highest(&*self.shape, at, old, |content, found| {
            found.subtract(&content.blocks.matching(&self.open));
        });
        for top in tops.into_iter().flatten() {
            let state = |by| old.state(top.offset([0, by, 0])).unwrap_or(StateId::KEEP);
            let above = state(1);
            if above != StateId::KEEP && !self.open.contains(above) {
                continue;
            }
            let changed = (self.change)(Column {
                above,
                top: state(0),
                below: state(-1),
            });
            for (by, state) in [(-1, changed.below), (0, changed.top), (1, changed.above)] {
                let place = top.offset([0, by, 0]);
                let section = usize::try_from((place.y >> 4) - first).ok();
                if state != StateId::KEEP
                    && let Some(section) = section.and_then(|section| new.get_mut(section))
                {
                    section.blocks.set(place.index(), state);
                }
            }
        }
    }
}

impl Debug for Weather {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Weather")
            .field("shape", &self.shape)
            .finish_non_exhaustive()
    }
}
