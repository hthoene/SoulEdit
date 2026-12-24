//! An image that lies on the ground: `//image`.

use super::{BlockOperation, Reach};
use crate::common::buffers::Buffers;
use crate::common::pos::{BlockBox, SECTION_BLOCKS, SectionPos};
use crate::common::random::PositionRandom;
use crate::common::section::{BlockSet, SectionContent};
use crate::common::state::{CHOICES, Matching, StateId};
use crate::picture::{Picture, scaled};
use crate::world::OldWorld;

/// So many colours are remembered with their blocks, a power of 2.
const REMEMBERED: usize = 4_096;
/// What no colour is equal to.
const NO_COLOR: u32 = u32::MAX;

/// Puts blocks of the colours of an image, its upper edge in the north.
#[derive(Debug)]
pub struct Image {
    picture: Picture,
    area: BlockBox,
    matching: Matching,
    random: Option<PositionRandom>,
    buffers: Buffers<Buffer>,
}

/// What a worker keeps from one section to the next.
#[derive(Debug)]
struct Buffer {
    /// Colours with the blocks found for them, each at the place its number gives.
    remembered: Vec<(u32, [Option<StateId>; CHOICES])>,
    /// The states of the section.
    states: Vec<StateId>,
    /// Which of them each block gets.
    picks: Box<[u16; SECTION_BLOCKS]>,
}

impl Buffer {
    fn new() -> Self {
        Self {
            remembered: vec![(NO_COLOR, [None; CHOICES]); REMEMBERED],
            states: Vec::new(),
            picks: Box::new([0; SECTION_BLOCKS]),
        }
    }

    fn found(&mut self, color: u32, matching: &Matching) -> [Option<StateId>; CHOICES] {
        // Neighbouring colours are often in the same image, so they get places of their own.
        let place = color ^ color >> 5 ^ color >> 11;
        let entry = &mut self.remembered[place as usize % REMEMBERED];
        if entry.0 != color {
            *entry = (color, matching.states(color));
        }
        entry.1
    }

    /// The place of a state among those of the section.
    fn pick(&mut self, state: StateId) -> u16 {
        let known = self.states.iter().position(|&other| other == state);
        let place = known.unwrap_or_else(|| {
            self.states.push(state);
            self.states.len() - 1
        });
        u16::try_from(place).unwrap_or(u16::MAX)
    }
}

impl Image {
    /// Stretches an image over the lowest layer of a box. With `random` each block is one of the
    /// three nearest, else always the nearest.
    pub fn new(
        picture: Picture,
        area: BlockBox,
        matching: Matching,
        random: Option<PositionRandom>,
    ) -> Self {
        let (min, max) = (area.min(), area.max());
        Self {
            picture,
            area: BlockBox::new(min, max.offset([0, min.y - max.y, 0])),
            matching,
            random,
            buffers: Buffers::default(),
        }
    }
}

impl BlockOperation for Image {
    fn bounds(&self) -> BlockBox {
        self.area
    }

    fn reach(&self) -> Reach {
        Reach::NONE
    }

    fn compute(&self, at: SectionPos, _: &dyn OldWorld, new: &mut SectionContent) {
        let area = BlockSet::from_box(at, &self.area);
        let (min, max) = (self.area.min(), self.area.max());
        let blocks = [max.x.abs_diff(min.x) + 1, max.z.abs_diff(min.z) + 1];
        let pixels = self.picture.size();
        self.buffers.lend(Buffer::new, |buffer| {
            buffer.states.clear();
            let mut set = BlockSet::EMPTY;
            for block in area.iter() {
                let pos = at.block(block);
                let from = [pos.x.abs_diff(min.x), pos.z.abs_diff(min.z)];
                let pixel = [0, 1].map(|axis| scaled(from[axis], blocks[axis], pixels[axis]));
                let Some(color) = self.picture.color(pixel) else {
                    continue;
                };
                let found = buffer.found(color, &self.matching);
                let number = self.random.map_or(0, |random| {
                    usize::try_from(random.at(pos) % CHOICES as u64).unwrap_or(0)
                });
                if let Some(state) = found[number].or(found[0]) {
                    buffer.picks[block.get()] = buffer.pick(state);
                    set.insert(block);
                }
            }
            new.blocks.fill_picked(&set, &buffer.states, &buffer.picks);
        });
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::io::Cursor;
    use std::sync::Arc;

    use crate::common::pos::BlockPos;
    use crate::common::state::StateSet;
    use crate::engine::Memory;
    use crate::picture::{PictureReading, Pixel, PixelRows};
    use crate::sim::{SimClock, SimWorld, png, states};

    use super::*;

    const WHITE: Pixel = [255, 255, 255, 255];
    const RED: Pixel = [0xa0, 0x20, 0x20, 255];
    const NOTHING: Pixel = [0, 0, 0, 0];

    fn picture(size: [u32; 2], pixels: &[Pixel]) -> Picture {
        let file = Box::new(Cursor::new(png(size, pixels)));
        let mut reading = PictureReading::new(
            PixelRows::open(file, 64).unwrap(),
            size,
            &Arc::new(Memory::new(0)),
        )
        .unwrap();
        reading.step().unwrap().unwrap()
    }

    /// The names of the blocks an image puts on a box, `None` for those that stay.
    fn laid(
        picture: Picture,
        area: BlockBox,
        random: Option<PositionRandom>,
    ) -> impl Fn(i32, i32) -> Option<String> {
        let table = Arc::new(states());
        let matching = Matching {
            table: Arc::clone(&table),
            colors: Arc::default(),
            max_unevenness: 100,
            forbidden: StateSet::new(),
        };
        let image = Image::new(picture, area, matching, random);
        let world = SimWorld::new(0..=0, StateId::KEEP, SimClock::default());
        move |x, z| {
            let pos = BlockPos::new(x, area.min().y, z);
            let mut new = SectionContent::keep(pos.section().y);
            image.compute(pos.section(), &world, &mut new);
            let state = new.blocks.get(pos.index());
            (state != StateId::KEEP).then(|| table.block_of(state).unwrap().name().to_owned())
        }
    }

    fn area(min: [i32; 2], max: [i32; 2]) -> BlockBox {
        let corner = |[x, z]: [i32; 2]| BlockPos::new(x, 5, z);
        BlockBox::new(corner(min), corner(max))
    }

    #[test]
    fn north_is_up_and_what_is_see_through_stays() {
        let picture = picture([2, 2], &[RED, WHITE, NOTHING, RED]);
        // Over the corner of four chunks.
        let at = laid(picture, area([-1, -1], [0, 0]), None);
        assert_eq!(at(-1, -1).unwrap(), "minecraft:red_wool");
        assert_ne!(at(0, -1).unwrap(), "minecraft:red_wool");
        assert_eq!(at(-1, 0), None);
        assert_eq!(at(0, 0).unwrap(), "minecraft:red_wool");
        assert_eq!((at(1, 0), at(0, 1)), (None, None));
    }

    #[test]
    fn a_larger_area_repeats_the_pixels() {
        let picture = picture([2, 1], &[RED, NOTHING]);
        let at = laid(picture, area([10, 10], [15, 12]), None);
        for z in 10..=12 {
            for x in 10..=15 {
                assert_eq!(at(x, z).is_some(), x <= 12, "{x} {z}");
            }
        }
    }

    #[test]
    fn at_random_one_of_the_nearest_is_taken() {
        let random = Some(PositionRandom::new(1));
        let at = laid(picture([1, 1], &[RED]), area([0, 0], [15, 15]), random);
        let found: HashSet<_> = (0..16)
            .flat_map(|x| (0..16).map(move |z| (x, z)))
            .map(|(x, z)| at(x, z).unwrap())
            .collect();
        assert_eq!(found.len(), CHOICES);
        assert!(found.contains("minecraft:red_wool"));
    }
}
