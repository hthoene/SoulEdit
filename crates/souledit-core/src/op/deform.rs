//! Moving blocks by a formula: `//deform`.

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use super::moving::{copy_block, empty_replaced};
use super::{BlockOperation, Operation, Reach, SearchOperation, SearchStep, Walk};
use crate::clipboard::{Clipboard, Filter, HeldClipboard};
use crate::common::context::Tile;
use crate::common::pos::{BlockBox, BlockPos, ChunkPos, SectionPos};
use crate::common::section::{BlockSet, SectionContent};
use crate::common::shape::Shape;
use crate::common::shared::Failure;
use crate::common::state::{StateId, StateTable};
use crate::expr::{ExprError, ExprErrorKind, Formula, Space};
use crate::pattern::gather::coordinates;
use crate::world::OldWorld;

/// As many sections as a step of the search computes at most: some ten milliseconds.
const SECTIONS_AT_ONCE: usize = 256;
/// The formula is asked for so many blocks at once.
const LAYER_BLOCKS: usize = 256;
/// Up to so many chunks are read at once before anything is computed.
pub(super) const SMALL: u64 = 256;
/// The blocks may come from an area of at most so many chunks.
pub(super) const MOST_CHUNKS: u64 = 1 << 16;
/// The places of up to so many blocks are measured at once if the formula is quick.
const FEW: u64 = 4096;
/// The most sections of a clipboard that one section keeps unpacked.
const MOST_UNPACKED: usize = 64;

/// Fetches each block of a shape from the place that a formula changes its coordinates to.
#[derive(Debug)]
pub struct Deform {
    /// The blocks to replace.
    pub shape: Arc<dyn Shape>,
    /// Changes `x`, `y` and `z`.
    pub formula: Formula,
    /// The world; there is only air outside.
    pub world: BlockBox,
    /// The state of air.
    pub air: StateId,
}

/// Where the blocks come from.
#[derive(Debug)]
enum Source {
    World(Reach),
    Clipboard {
        clipboard: Arc<Clipboard>,
        tile: Box<dyn Tile>,
        /// Where the clipboard lies.
        area: BlockBox,
        /// The coordinates of the formula there.
        space: Space,
    },
}

#[derive(Debug)]
struct Fetching {
    deform: Deform,
    source: Source,
}

/// The first half of an edit: finds out how far away the blocks are fetched from.
struct Measuring {
    deform: Option<Deform>,
    /// The chunks still to be computed.
    chunks: Box<dyn Iterator<Item = ChunkPos> + Send + Sync>,
    chunks_at_once: usize,
    /// Those of the next step.
    next: Vec<ChunkPos>,
    walk: Walk,
    /// The section it is at, and how many layers of it are computed.
    layers: Option<(SectionPos, u8)>,
    /// The longest way along an axis.
    farthest: u32,
    /// A box around the places.
    places: Option<BlockBox>,
}

/// Nothing is known of the world.
struct Nowhere;

impl OldWorld for Nowhere {
    fn section(&self, _: SectionPos) -> Option<&SectionContent> {
        None
    }
}

/// The place that variables stand for, `None` if they are no numbers.
fn place(space: &Space, variables: &[f64]) -> Option<BlockPos> {
    let at = [variables[0], variables[1], variables[2]];
    (!at.iter().any(|n| n.is_nan())).then(|| space.block(at))
}

/// The number of chunks a box touches.
pub(super) fn chunk_count(area: &BlockBox) -> u64 {
    let (low, high) = (area.min().section(), area.max().section());
    let [x, z] = [(low.x, high.x), (low.z, high.z)].map(|(low, high)| high.abs_diff(low));
    (u64::from(x) + 1) * (u64::from(z) + 1)
}

/// The chunks of a box in rows along its shorter side, as the engine goes through them. A formula
/// with a memory gives the same results again only in the same order.
fn in_order(area: BlockBox) -> Box<dyn Iterator<Item = ChunkPos> + Send + Sync> {
    let (low, high) = (area.min().section(), area.max().section());
    let (xs, zs) = (low.x..=high.x, low.z..=high.z);
    if high.x.abs_diff(low.x) <= high.z.abs_diff(low.z) {
        Box::new(zs.flat_map(move |z| xs.clone().map(move |x| ChunkPos::new(x, z))))
    } else {
        Box::new(xs.flat_map(move |x| zs.clone().map(move |z| ChunkPos::new(x, z))))
    }
}

impl Deform {
    /// Fetches the blocks from the world. For a small shape and a quick formula it is known at once
    /// where from, so that no search has to come first.
    pub fn into_operation(self) -> Operation {
        let bounds = self.shape.bounds();
        let heights = bounds.section_heights().count().max(1);
        let is_known = bounds.volume() <= FEW && self.formula.expression().is_quick();
        let mut measuring = Measuring {
            chunks: in_order(bounds),
            chunks_at_once: (SECTIONS_AT_ONCE / heights).max(1),
            next: Vec::new(),
            walk: Walk::default(),
            layers: None,
            farthest: 0,
            places: None,
            deform: Some(self),
        };
        if is_known {
            measuring.next = measuring.chunks.by_ref().collect();
            while measuring.measure(&Nowhere) {}
            if let Some(operation) = measuring.finish() {
                return operation;
            }
        }
        Operation::Search(Box::new(measuring))
    }

    /// Fetches the blocks from a clipboard that lies around its origin. `space` are the
    /// coordinates of the formula there.
    pub fn from_clipboard(
        self,
        held: &HeldClipboard,
        space: Space,
        states: &Arc<StateTable>,
    ) -> Operation {
        Operation::Block(Box::new(Fetching {
            source: Source::Clipboard {
                clipboard: Arc::clone(&held.clipboard),
                tile: held.tile(states, Filter::default()),
                area: held.bounds_at(held.clipboard.origin()),
                space,
            },
            deform: self,
        }))
    }
}

impl Measuring {
    /// Asks the formula for the next layer. Answers whether there was one.
    fn measure(&mut self, old: &dyn OldWorld) -> bool {
        let Some(deform) = &self.deform else {
            return false;
        };
        let (at, layer) = if let Some(layers) = self.layers {
            layers
        } else {
            let heights = deform.shape.bounds().section_heights();
            let Some(at) = self.walk.next(&self.next, &heights) else {
                return false;
            };
            (at, 0)
        };
        self.layers = (layer < 15).then_some((at, layer + 1));
        let mut set = deform.shape.blocks_in(at);
        if set.is_empty() {
            self.layers = None;
            return true;
        }
        let first = usize::from(layer) * LAYER_BLOCKS;
        set.intersect(&BlockSet::from_rows(first..first + LAYER_BLOCKS));
        if !set.is_empty() {
            // Numbers instead of boxes: this runs for each block.
            let (mut low, mut high) = ([i32::MAX; 3], [i32::MIN; 3]);
            let mut farthest = 0;
            deform.formula.each(at, old, &set, |block, _, variables| {
                let own = at.block(block);
                let from = place(deform.formula.space(), variables);
                let Some(from) = from.filter(|&from| from != own && deform.world.contains(from))
                else {
                    return;
                };
                let ways = [(own.x, from.x), (own.y, from.y), (own.z, from.z)];
                for (axis, (own, from)) in ways.into_iter().enumerate() {
                    low[axis] = low[axis].min(from);
                    high[axis] = high[axis].max(from);
                    farthest = farthest.max(own.abs_diff(from));
                }
            });
            if low[0] <= high[0] {
                let [low, high] = [low, high].map(|[x, y, z]| BlockPos::new(x, y, z));
                let found = BlockBox::new(low, high);
                self.places = Some(self.places.map_or(found, |all| all.union(&found)));
                self.farthest = self.farthest.max(farthest);
            }
        }
        true
    }

    /// The second half: `None` if there is nothing to do.
    fn finish(&mut self) -> Option<Operation> {
        let deform = self.deform.as_ref()?;
        let shape = deform.shape.bounds();
        // Air from outside the world comes from nowhere.
        let places = self.places.unwrap_or(shape);
        let chunks = chunk_count(&places);
        let around = shape.grown(self.farthest);
        let is_near = self.farthest <= crate::parse::MAX_DISTANCE.unsigned_abs();
        let reach = if is_near && (chunks > SMALL || chunk_count(&around) <= chunks) {
            Reach::blocks(self.farthest)
        } else if chunks <= MOST_CHUNKS {
            Reach::area(places)
        } else {
            deform.formula.fail(ExprError {
                at: deform.formula.span(),
                kind: ExprErrorKind::TooScattered,
            });
            return None;
        };
        deform.formula.forget();
        Some(Operation::Block(Box::new(Fetching {
            source: Source::World(reach),
            deform: self.deform.take()?,
        })))
    }
}

impl SearchOperation for Measuring {
    fn bounds(&self) -> BlockBox {
        let shape = self.deform.as_ref().map(|deform| deform.shape.bounds());
        shape.unwrap_or_else(|| {
            let origin = BlockPos::new(0, 0, 0);
            BlockBox::new(origin, origin)
        })
    }

    fn reach(&self) -> Reach {
        let deform = self.deform.as_ref();
        deform.map_or(Reach::NONE, |deform| deform.formula.reach())
    }

    fn failure(&self) -> Option<&Failure> {
        self.deform.as_ref()?.formula.failure()
    }

    fn step(&mut self, _: &[ChunkPos], old: &dyn OldWorld) -> SearchStep {
        if self.measure(old) {
            return SearchStep::Again;
        }
        self.next = self.chunks.by_ref().take(self.chunks_at_once).collect();
        let Some(deform) = self.deform.as_ref().filter(|_| !self.next.is_empty()) else {
            return self.finish().map_or(SearchStep::Done, SearchStep::Go);
        };
        // Most formulas look at no block.
        SearchStep::Read(if deform.formula.expression().looks_around() {
            self.next.clone()
        } else {
            Vec::new()
        })
    }
}

impl fmt::Debug for Measuring {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Measuring").field(&self.deform).finish()
    }
}

impl Fetching {
    /// A section of a clipboard as if it were in the world.
    fn unpack(&self, tile: &dyn Tile, area: &BlockBox, at: SectionPos) -> SectionContent {
        let mut content = SectionContent::keep(at.y);
        let set = BlockSet::from_box(at, area);
        if !set.is_empty() {
            let (start, corner) = (at.bounds().min(), area.min());
            let axis = |own: i32, corner: i32| coordinates(|step| own + step - corner);
            let from = [
                axis(start.x, corner.x),
                axis(start.y, corner.y),
                axis(start.z, corner.z),
            ];
            if let Err(error) = tile.fill(&from, &set, &mut content) {
                self.deform
                    .formula
                    .shared()
                    .fail(Failure::Clipboard(error.to_string()));
            }
        }
        content
    }
}

impl BlockOperation for Fetching {
    fn bounds(&self) -> BlockBox {
        self.deform.shape.bounds()
    }

    fn reach(&self) -> Reach {
        let formula = self.deform.formula.reach();
        match &self.source {
            Source::World(reach) => formula.and(*reach),
            Source::Clipboard { .. } => formula,
        }
    }

    fn failure(&self) -> Option<&Failure> {
        self.deform.formula.failure()
    }

    fn compute(&self, at: SectionPos, old: &dyn OldWorld, new: &mut SectionContent) {
        self.fetch(at, old, &self.deform.shape.blocks_in(at), new);
        if let Some(old) = old.section(at) {
            empty_replaced(old, new);
        }
    }

    fn has_parts(&self) -> bool {
        true
    }

    fn compute_part(
        &self,
        at: SectionPos,
        old: &dyn OldWorld,
        part: &BlockSet,
        new: &mut SectionContent,
    ) {
        let mut set = self.deform.shape.blocks_in(at);
        set.intersect(part);
        self.fetch(at, old, &set, new);
        // What it adds to blocks of other parts it adds only once.
        if let Some(old) = old.section(at) {
            empty_replaced(old, new);
        }
    }
}

impl Fetching {
    /// Fetches the blocks of `set`.
    fn fetch(&self, at: SectionPos, old: &dyn OldWorld, set: &BlockSet, new: &mut SectionContent) {
        let Deform {
            formula,
            world,
            air,
            ..
        } = &self.deform;
        if set.is_empty() {
            return;
        }
        match &self.source {
            Source::World(_) => {
                // Neighbours mostly come from the same section.
                let mut last = None;
                formula.each(at, old, set, |block, _, variables| {
                    let Some(from) = place(formula.space(), variables) else {
                        return;
                    };
                    if !world.contains(from) {
                        new.blocks.set(block, *air);
                        return;
                    }
                    let there = from.section();
                    let content = match last {
                        Some((known, content)) if known == there => content,
                        _ => old.section(there),
                    };
                    last = Some((there, content));
                    // What is not loaded changes nothing.
                    if let Some(content) = content
                        && from != at.block(block)
                    {
                        copy_block((content, from.index()), block, new);
                    }
                });
            }
            Source::Clipboard {
                clipboard,
                tile,
                area,
                space,
            } => {
                // A copy that was cancelled does not empty the region.
                if clipboard.content().is_err() {
                    return;
                }
                let mut sections: HashMap<SectionPos, SectionContent> = HashMap::new();
                formula.each(at, old, set, |block, _, variables| {
                    let Some(from) = place(space, variables) else {
                        return;
                    };
                    new.blocks.set(block, *air);
                    if !area.contains(from) {
                        return;
                    }
                    let there = from.section();
                    if sections.len() >= MOST_UNPACKED && !sections.contains_key(&there) {
                        sections.clear();
                    }
                    let unpack = || self.unpack(&**tile, area, there);
                    let content = sections.entry(there).or_insert_with(unpack);
                    if content.blocks.get(from.index()) != StateId::KEEP {
                        copy_block((content, from.index()), block, new);
                    }
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::pos::BlockIndex;
    use crate::common::section::BlockEntity;
    use crate::sim::{SimWorld, landscape};

    /// Where a formula fetches a block from.
    type From = fn(BlockPos) -> BlockPos;

    /// What a formula makes of a box, and the reach it found.
    fn deformed(text: &str, area: BlockBox, space: Space) -> (SimWorld, SimWorld, Option<Reach>) {
        let (world, context) = landscape(4);
        let low = BlockPos::new(-1000, 0, -1000);
        let deform = Deform {
            shape: Arc::new(area),
            formula: Formula::parse(text, space, &[], &context).unwrap(),
            world: BlockBox::new(low, BlockPos::new(1000, 47, 1000)),
            air: context.states.parse("air").unwrap(),
        };
        let Operation::Search(mut search) = deform.into_operation() else {
            unreachable!()
        };
        let mut chunks = Vec::new();
        let operation = loop {
            match search.whole_step(&chunks, &world) {
                SearchStep::Read(next) => chunks = next,
                SearchStep::Go(Operation::Block(operation)) => break operation,
                _ => return (world.clone(), world, None),
            }
        };
        let mut new = world.clone();
        for chunk in area.chunks() {
            for y in area.section_heights() {
                let mut content = [SectionContent::keep(y)];
                operation.compute(chunk.section(y), &world, &mut content[0]);
                crate::world::WorldAccess::write(&mut new, chunk, &content).unwrap();
            }
        }
        (world, new, Some(operation.reach()))
    }

    fn data(world: &SimWorld, at: BlockPos) -> Option<BlockEntity> {
        let mut entities = world.section(at.section())?.block_entities.iter();
        let entity = entities.find(|entity| entity.block == at.index())?;
        Some(BlockEntity {
            block: BlockIndex::at(0, 0, 0),
            data: entity.data.clone(),
        })
    }

    #[test]
    fn each_block_comes_from_where_the_formula_says() {
        let area = BlockBox::new(BlockPos::new(-7, 2, -9), BlockPos::new(20, 45, 11));
        let min = area.min();
        let cases: [(&str, From, Reach); 4] = [
            ("y-=1", |p| BlockPos { y: p.y - 1, ..p }, Reach::blocks(1)),
            (
                "gmegabuf(0,gmegabuf(0)+1); x+=gmegabuf(0)>0; y+=5",
                |p| BlockPos::new(p.x + 1, p.y + 5, p.z),
                Reach {
                    in_order: true,
                    ..Reach::area(BlockBox::new(
                        min.offset([1, 5, 0]),
                        BlockPos::new(21, 47, 11),
                    ))
                },
            ),
            (
                "x+=200; z-=130",
                |p| BlockPos::new(p.x + 200, p.y, p.z - 130),
                Reach::area(BlockBox::new(
                    min.offset([200, 0, -130]),
                    area.max().offset([200, 0, -130]),
                )),
            ),
            ("x=0/0", |p| p, Reach::blocks(0)),
        ];
        for (text, from, reach) in cases {
            let (old, new, found) = deformed(text, area, Space::WORLD);
            assert_eq!(found, Some(reach), "{text}");
            let around = area.grown(2);
            for chunk in around.chunks() {
                for y in 0..=2 {
                    for at in BlockIndex::all().map(|b| chunk.section(y).block(b)) {
                        let from = if area.contains(at) { from(at) } else { at };
                        let expected = if (0..48).contains(&from.y) {
                            (old.state(from), data(&old, from))
                        } else {
                            (old.state(BlockPos::new(500, 0, 0)), None)
                        };
                        assert_eq!((new.state(at), data(&new, at)), expected, "{text} {at:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_formula_that_goes_too_far_ends_the_edit() {
        let area = BlockBox::new(BlockPos::new(-7, 2, -9), BlockPos::new(20, 45, 11));
        let (old, context) = landscape(4);
        let deform = Deform {
            shape: Arc::new(area),
            formula: Formula::parse("x*=1e5;z*=1e5", Space::WORLD, &[], &context).unwrap(),
            world: BlockBox::new(
                BlockPos::new(-30_000_000, 0, -30_000_000),
                BlockPos::new(30_000_000, 47, 30_000_000),
            ),
            air: context.states.parse("air").unwrap(),
        };
        let Operation::Search(mut search) = deform.into_operation() else {
            unreachable!()
        };
        while !matches!(search.whole_step(&[], &old), SearchStep::Done) {}
        assert!(context.shared.failure().is_some());
    }
}
