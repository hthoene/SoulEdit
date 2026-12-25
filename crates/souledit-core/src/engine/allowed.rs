//! Where an edit may change the world.

use std::collections::HashMap;
use std::fmt::Debug;
use std::sync::Arc;

use crate::common::biome::BiomeId;
use crate::common::nbt::{Compound, Tag};
use crate::common::pos::SectionPos;
use crate::common::section::{BlockSet, SectionContent};
use crate::common::state::{Block, StateId, StateSet, StateTable};
use crate::entity::{LIMITS, riders};
use crate::world::Entity;

/// The positions an edit may change, whatever is there. Asked in the background by several jobs
/// at once, and only about positions that would change.
pub trait Allowed: Debug + Send + Sync {
    /// Takes the positions out of `set` that may not be changed.
    fn retain(&self, at: SectionPos, set: &mut BlockSet);

    /// Whether an entity may be removed that stands at a position that may be changed.
    fn may_remove(&self, _: &Entity) -> bool {
        true
    }
}

/// Blocks that an edit may not place, wherever they come from.
#[derive(Debug)]
pub struct Forbidden {
    states: StateSet,
    table: Arc<StateTable>,
    /// Only if water is among them.
    wet: Option<Wet>,
}

/// Blocks with water in them.
#[derive(Debug)]
struct Wet {
    water: StateId,
    /// Each with what stands there without its water, [`StateId::KEEP`] for plants that are never
    /// without.
    dry: HashMap<StateId, StateId>,
}

/// Blocks that always stand in water and leave it behind.
const WATER_PLANTS: [&str; 5] = [
    "kelp",
    "kelp_plant",
    "seagrass",
    "tall_seagrass",
    "bubble_column",
];

/// The keys under which an entity carries a block that it can put down.
const CARRIED: [&str; 2] = ["BlockState", "carriedBlockState"];

impl Forbidden {
    /// These states; `None` if there are none, which then costs nothing.
    pub fn new(states: StateSet, table: Arc<StateTable>) -> Option<Arc<Self>> {
        (!states.is_empty()).then(|| {
            let wet = Wet::among(&states, &table);
            Arc::new(Self { states, table, wet })
        })
    }

    /// Leaves out these blocks as [`take_out`] does, and the water in others where `old` has none.
    pub(super) fn refuse(
        &self,
        old: Option<&SectionContent>,
        new: &mut SectionContent,
    ) -> Option<(Refused, u32)> {
        let refused = take_out(new, |state| self.states.contains(state));
        let water = self.wet.as_ref().zip(old);
        let Some(left_out) = water.and_then(|(wet, old)| wet.drain(old, new)) else {
            return refused;
        };
        let mut refused = refused.map_or_else(Vec::new, |(refused, _)| refused);
        refused.push(left_out);
        Some((refused, new.changes().count()))
    }

    /// The name of the block of a state.
    pub(super) fn name(&self, state: StateId) -> Arc<str> {
        Arc::from(self.table.block_of(state).map_or("", Block::name))
    }

    /// Whether an entity brings such a block along, as falling sand does.
    pub(super) fn is_carried_by(&self, entity: &Entity) -> bool {
        entity
            .data
            .decode(LIMITS)
            .is_ok_and(|data| self.is_carried_in(&data))
    }

    fn is_carried_in(&self, data: &Compound) -> bool {
        // Displays only show theirs.
        let is_shown = matches!(data.get("id"), Some(Tag::String(id)) if id.ends_with("_display"));
        let is_forbidden = |key: &&str| {
            let Some(Tag::Compound(block)) = data.get(key) else {
                return false;
            };
            let Some(Tag::String(name)) = block.get("Name") else {
                return false;
            };
            let block = self.table.find(name).map(|id| self.table.block(id));
            block.is_some_and(|block| {
                let mut states = block.states().filter_map(|number| self.table.state(number));
                states.any(|state| self.states.contains(state))
            })
        };
        !is_shown && CARRIED.iter().any(is_forbidden)
            || riders(data).any(|rider| self.is_carried_in(rider))
    }
}

impl Wet {
    fn among(states: &StateSet, table: &StateTable) -> Option<Self> {
        let water = table.block(table.find("water")?);
        let mut water = water.states().filter_map(|number| table.state(number));
        let water = water.find(|&state| states.contains(state))?;
        let mut dry = HashMap::new();
        for block in table.blocks() {
            let waterlogged = block.property("waterlogged");
            for state in block.states().filter_map(|number| table.state(number)) {
                if let Some(property) = waterlogged
                    && block.value(state, property) == Some("true")
                    && let Some(without) = block.with(state, property, "false")
                {
                    dry.insert(state, without);
                }
            }
        }
        for plant in WATER_PLANTS.iter().filter_map(|name| table.find(name)) {
            let states = table.block(plant).states();
            dry.extend(states.filter_map(|number| Some((table.state(number)?, StateId::KEEP))));
        }
        Some(Self { water, dry })
    }

    /// Takes the water out of the blocks that would bring it to where there is none. Answers how
    /// many these are.
    fn drain(&self, old: &SectionContent, new: &mut SectionContent) -> Option<(StateId, u32)> {
        let palette = new.blocks.palette().iter();
        let known = palette.filter_map(|state| Some((*state, *self.dry.get(state)?)));
        let known: Vec<_> = known.collect();
        if known.is_empty() {
            return None;
        }
        let had_water = |state| state == self.water || self.dry.contains_key(&state);
        let had_water = old.blocks.blocks_where(had_water);
        let mut count = 0;
        for (state, dry) in known {
            let mut blocks = new.blocks.blocks_of(state);
            blocks.subtract(&had_water);
            count += blocks.count();
            new.blocks.fill_set(&blocks, dry);
            // Perhaps it stands there already.
            blocks.intersect(&old.blocks.blocks_of(dry));
            new.blocks.fill_set(&blocks, StateId::KEEP);
        }
        (count > 0).then_some((self.water, count))
    }
}

/// Blocks that were left out, and how many of each.
pub(super) type Refused = Vec<(StateId, u32)>;

/// Leaves these blocks as they are. Answers which that were and how many positions still change,
/// `None` if there are none.
pub(super) fn take_out(
    new: &mut SectionContent,
    is_out: impl Fn(StateId) -> bool,
) -> Option<(Refused, u32)> {
    let mut all = BlockSet::EMPTY;
    let mut refused = Vec::new();
    for &state in new.blocks.palette() {
        if state == StateId::KEEP || !is_out(state) {
            continue;
        }
        let mut blocks = new.blocks.blocks_of(state);
        blocks.subtract(&all);
        if !blocks.is_empty() {
            refused.push((state, blocks.count()));
            all.unite(&blocks);
        }
    }
    (!refused.is_empty()).then(|| (refused, leave(new, &all)))
}

/// Leaves blocks and their data as they are and answers how many positions still change.
pub(super) fn leave(section: &mut SectionContent, blocks: &BlockSet) -> u32 {
    section.blocks.fill_set(blocks, StateId::KEEP);
    section
        .block_entities
        .retain(|entity| !blocks.contains(entity.block));
    section.changes().count()
}

/// Leaves as it is what may not be changed. `changed` are the blocks that differ from `old`;
/// those left out are taken out of it. Answers how many positions are left out.
pub(super) fn leave_out(
    allowed: &dyn Allowed,
    at: SectionPos,
    old: &SectionContent,
    new: &mut SectionContent,
    changed: &mut BlockSet,
) -> u32 {
    let mut left_out = changed.clone();
    left_out.unite(&new.differing_biomes(old));
    if left_out.is_empty() {
        return 0;
    }
    let mut kept = left_out.clone();
    allowed.retain(at, &mut kept);
    left_out.subtract(&kept);
    if left_out.is_empty() {
        return 0;
    }
    changed.subtract(&left_out);
    new.blocks.fill_set(&left_out, StateId::KEEP);
    new.block_entities.retain(|e| !left_out.contains(e.block));
    if let Some(biomes) = &mut new.biomes {
        biomes.fill_set(&left_out, BiomeId::KEEP);
    }
    left_out.count()
}
