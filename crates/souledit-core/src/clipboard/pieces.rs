//! The same blocks at several places: along a curve or strewn over a surface.

use std::sync::Arc;

use super::paste::put;
use crate::common::context::Tile;
use crate::common::pos::{BlockBox, BlockPos, ChunkPos, SectionPos};
use crate::common::random::PositionRandom;
use crate::common::section::{BlockSet, SectionContent};
use crate::common::shape::Shape;
use crate::common::shared::{Failure, Shared};
use crate::common::state::StateId;
use crate::mask::Mask;
use crate::op::{
    BlockOperation, BoxOperation, NewSections, Reach, choose, empty_replaced, is_sparse,
};
use crate::world::OldWorld;

/// Tiles and the places of their lowest corners. Where two overlap, the later one wins.
#[derive(Debug)]
pub struct Pieces {
    /// The tiles.
    pub tiles: Vec<Box<dyn Tile>>,
    /// The numbers of tiles, and where they come to lie.
    pub places: Vec<(usize, BlockPos)>,
    /// The part of the world they may change.
    pub bounds: BlockBox,
    /// Tells when a tile could not be read.
    pub shared: Arc<Shared>,
}

/// The box a tile covers.
fn area(tile: &dyn Tile, corner: BlockPos) -> BlockBox {
    let reach = tile
        .size()
        .map(|n| i32::try_from(n - 1).unwrap_or(i32::MAX));
    BlockBox::new(corner, corner.offset(reach))
}

/// Puts the parts of pieces into a section, the last one first.
fn lay(
    tiles: &[Box<dyn Tile>],
    places: &[(usize, BlockPos)],
    (at, bounds): (SectionPos, &BlockBox),
    (old, new, shared): (&dyn OldWorld, &mut SectionContent, &Shared),
) {
    let mut open = BlockSet::from_box(at, bounds);
    for &(number, corner) in places.iter().rev() {
        let tile = &*tiles[number];
        let mut set = BlockSet::from_box(at, &area(tile, corner));
        set.intersect(&open);
        if set.is_empty() {
            continue;
        }
        if let Err(error) = put(tile, corner, (at, &set), new) {
            shared.fail(Failure::Clipboard(error.to_string()));
            return;
        }
        open.subtract(&new.blocks.blocks_where(|state| state != StateId::KEEP));
    }
    if let Some(old) = old.section(at) {
        empty_replaced(old, new);
    }
}

impl BlockOperation for Pieces {
    fn bounds(&self) -> BlockBox {
        self.bounds
    }

    fn chunks(&self) -> Option<Vec<ChunkPos>> {
        let parts = self.places.iter();
        let parts = parts.filter_map(|&(number, corner)| {
            area(&*self.tiles[number], corner).intersection(&self.bounds)
        });
        let mut chunks: Vec<_> = parts.flat_map(|part| part.chunks()).collect();
        chunks.sort_unstable_by_key(|at| (at.x, at.z));
        chunks.dedup();
        is_sparse(&self.bounds, chunks.len()).then_some(chunks)
    }

    fn reach(&self) -> Reach {
        Reach::NONE
    }

    fn failure(&self) -> Option<&Failure> {
        self.shared.failure()
    }

    fn compute(&self, at: SectionPos, old: &dyn OldWorld, new: &mut SectionContent) {
        let place = (at, &self.bounds);
        lay(&self.tiles, &self.places, place, (old, new, &self.shared));
    }
}

/// Puts tiles on some blocks of a shape, each with its middle there and standing on it.
#[derive(Debug)]
pub struct Strew {
    /// Where.
    pub shape: Arc<dyn Shape>,
    /// Which blocks can be chosen.
    pub mask: Box<dyn Mask>,
    /// How many are chosen.
    pub points: usize,
    /// One of them is chosen for each place.
    pub tiles: Vec<Box<dyn Tile>>,
    /// The part of the world that may change.
    pub bounds: BlockBox,
    /// Decides about places and tiles.
    pub random: PositionRandom,
    /// That of the context the mask was read with.
    pub shared: Arc<Shared>,
}

impl BoxOperation for Strew {
    fn bounds(&self) -> BlockBox {
        self.bounds
    }

    fn reach(&self) -> Reach {
        self.mask.reach()
    }

    fn failure(&self) -> Option<&Failure> {
        self.shared.failure()
    }

    fn compute(&self, old: &dyn OldWorld, new: &mut NewSections) {
        let from = (&*self.shape, &*self.mask, self.random);
        let chosen = choose(from, (self.points, 1.0), None, old);
        let random = self.random.branch(1);
        let places = chosen.into_iter().filter_map(|at| {
            let number = random.at(at) % (self.tiles.len() as u64).max(1);
            let number = usize::try_from(number).ok()?;
            let [width, _, depth] = self.tiles.get(number)?.size();
            let half = |n: u32| -i32::try_from((n - 1) / 2).unwrap_or(0);
            Some((number, at.offset([half(width), 1, half(depth)])))
        });
        let places: Vec<_> = places.collect();
        let mut sections = Vec::new();
        for &(number, corner) in &places {
            if let Some(part) = area(&*self.tiles[number], corner).intersection(&self.bounds) {
                let heights = part.section_heights();
                let touched = part
                    .chunks()
                    .flat_map(|chunk| heights.clone().map(move |y| chunk.section(y)));
                sections.extend(touched);
            }
        }
        sections.sort_unstable_by_key(|at| (at.x, at.z, at.y));
        sections.dedup();
        for at in sections {
            let place = (at, &self.bounds);
            let into = (old, new.section(at), &*self.shared);
            lay(&self.tiles, &places, place, into);
        }
    }
}
