//! Copying an object that somebody clicks on, without a selection.

use std::collections::VecDeque;
use std::sync::{Arc, OnceLock};

use super::{Clipboard, ContentBuilder, Missing, Room};
use crate::common::pos::{BlockBox, BlockPos, ChunkPos};
use crate::common::section::{BlockSet, Section};
use crate::common::state::{StateId, StateSet};
use crate::op::{Reach, SearchOperation, SearchStep};
use crate::world::OldWorld;

/// The blocks a step looks at at most.
const BLOCKS_AT_ONCE: usize = 16_384;
/// Not part of the object, or not known yet.
const FAR: u16 = u16::MAX;

/// What came of it.
pub type Grabbed = Arc<OnceLock<Result<Arc<Clipboard>, Missing>>>;

/// Copies the blocks connected to one, also over edges and corners.
#[derive(Debug)]
pub struct Grab {
    from: BlockPos,
    /// Nothing outside is copied.
    area: BlockBox,
    /// The blocks it goes through as far as they reach.
    kind: StateSet,
    /// What is not part of anything.
    air: StateSet,
    /// Other blocks are copied up to so many steps from those of the kind.
    depth: u16,
    room: Room,
    most_block_entities: u64,
    /// The steps to each block of the area.
    steps: Vec<u16>,
    /// The blocks to go on from, those of the kind first.
    next: VecDeque<BlockPos>,
    /// The box around all that was found.
    around: BlockBox,
    found: Grabbed,
}

impl Grab {
    /// The object around the block `from`, as far as it lies in `area`: the blocks of its `kind`,
    /// and all others but `air` up to `depth` steps from them.
    pub fn new(
        (from, area): (BlockPos, BlockBox),
        (kind, air): (StateSet, StateSet),
        depth: u16,
        (room, most_block_entities): (Room, u64),
    ) -> (Self, Grabbed) {
        let found = Grabbed::default();
        let grab = Self {
            from,
            area,
            kind,
            air,
            depth: depth.min(FAR - 1),
            room,
            most_block_entities,
            steps: Vec::new(),
            next: VecDeque::new(),
            around: BlockBox::new(from, from),
            found: Arc::clone(&found),
        };
        (grab, found)
    }

    fn place(&self, at: BlockPos) -> usize {
        let min = self.area.min();
        let [width, _, depth] = self.area.size().map(|n| n as usize);
        let [x, y, z] = [
            at.x.abs_diff(min.x),
            at.y.abs_diff(min.y),
            at.z.abs_diff(min.z),
        ]
        .map(|n| n as usize);
        (y * depth + z) * width + x
    }

    fn visit(&mut self, at: BlockPos, old: &dyn OldWorld) {
        let steps = self.steps[self.place(at)];
        for (y, z) in (-1..=1).flat_map(|y| (-1..=1).map(move |z| (y, z))) {
            for x in -1..=1 {
                let beside = at.offset([x, y, z]);
                if !self.area.contains(beside) {
                    continue;
                }
                let Some(state) = old.state(beside).filter(|&state| !self.air.contains(state))
                else {
                    continue;
                };
                let is_kind = self.kind.contains(state);
                let needed = if is_kind { 0 } else { steps + 1 };
                let place = self.place(beside);
                if needed > self.depth || needed >= self.steps[place] {
                    continue;
                }
                self.steps[place] = needed;
                self.around = self.around.union(&BlockBox::new(beside, beside));
                if is_kind {
                    self.next.push_front(beside);
                } else {
                    self.next.push_back(beside);
                }
            }
        }
    }

    fn pack(&self, old: &dyn OldWorld) -> Result<Clipboard, Missing> {
        let mut builder = ContentBuilder::new(&self.around, self.room.clone())?;
        let heights = self.around.section_heights();
        let mut buffer = Section::uniform(StateId::KEEP);
        for chunk in self.around.chunks() {
            for at in heights.clone().map(|y| chunk.section(y)) {
                let Some(content) = old.section(at) else {
                    continue;
                };
                let area = BlockSet::from_box(at, &self.around);
                let found = area
                    .iter()
                    .filter(|&block| self.steps[self.place(at.block(block))] != FAR);
                let found: BlockSet = found.collect();
                buffer.fill(StateId::KEEP);
                buffer.fill_from(&found, &content.blocks, |block| block, Some);
                let entities = content.block_entities.iter();
                let entities = entities.filter(|entity| found.contains(entity.block));
                builder.put(at, &mut buffer, entities.cloned().collect(), None)?;
                if builder.block_entities() > self.most_block_entities {
                    return Err(Missing::TooManyBlockEntities);
                }
            }
        }
        let clipboard = Clipboard::new(self.around, self.from);
        clipboard.fill(Ok(builder.finish(Vec::new())?));
        Ok(clipboard)
    }
}

impl SearchOperation for Grab {
    fn bounds(&self) -> BlockBox {
        self.area
    }

    fn reach(&self) -> Reach {
        Reach::NONE
    }

    fn bytes(&self) -> usize {
        self.steps.len() * size_of::<u16>()
    }

    fn step(&mut self, _: &[ChunkPos], old: &dyn OldWorld) -> SearchStep {
        if self.steps.is_empty() {
            let count = self.area.size().iter().map(|&n| n as usize).product();
            self.steps = vec![FAR; count];
            let from = self.place(self.from);
            self.steps[from] = 0;
            self.next.push_back(self.from);
            return SearchStep::Read(self.area.chunks().collect());
        }
        for _ in 0..BLOCKS_AT_ONCE {
            let Some(at) = self.next.pop_front() else {
                let _ = self.found.set(self.pack(old).map(Arc::new));
                return SearchStep::Done;
            };
            self.visit(at, old);
        }
        SearchStep::Again
    }
}
