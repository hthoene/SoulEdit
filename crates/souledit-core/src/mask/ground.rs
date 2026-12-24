//! The ground around a section and how steep its surface is, for masks and patterns.

use crate::common::pos::{BlockIndex, SectionPos};
use crate::common::section::BlockSet;
use crate::common::state::StateSet;
use crate::world::OldWorld;

/// How far up and down the surface is searched.
pub const HEIGHT: i32 = 128;
/// The farthest a surface can be compared: one section around the own one.
pub const FARTHEST: i32 = 16;
/// The sections above and below the own one in which a search can end: up to the own surface and
/// from there on to that of another column.
const LOWEST: i32 = -HEIGHT / 16;
const LAYERS: usize = (HEIGHT / 16 * 3 + 1).unsigned_abs() as usize;

/// The height of a surface and what was said about it, `None` if it is too far up.
type Surface<T> = Option<(i32, T)>;

/// The ground around a section, each section of it looked at when it is first needed.
pub struct Ground<'a> {
    states: &'a StateSet,
    at: SectionPos,
    old: &'a dyn OldWorld,
    found: [Option<Box<BlockSet>>; LAYERS * 9],
}

impl<'a> Ground<'a> {
    /// The blocks with one of these states, seen from a section.
    pub fn new(states: &'a StateSet, at: SectionPos, old: &'a dyn OldWorld) -> Self {
        Self {
            states,
            at,
            old,
            found: std::array::from_fn(|_| None),
        }
    }

    /// Whether there is ground; coordinates count from the section on.
    fn is_at(&mut self, [x, y, z]: [i32; 3]) -> bool {
        let step = [x >> 4, y >> 4, z >> 4];
        let place = ((step[1] - LOWEST) * 3 + step[2] + 1) * 3 + step[0] + 1;
        let Some(found) = usize::try_from(place)
            .ok()
            .and_then(|p| self.found.get_mut(p))
        else {
            return false;
        };
        let found = found.get_or_insert_with(|| {
            let content = self.old.section(self.at.offset(step));
            let ground = content.map(|content| content.blocks.matching(self.states));
            Box::new(ground.unwrap_or(BlockSet::EMPTY))
        });
        found.contains(BlockIndex::at(x & 15, y & 15, z & 15))
    }

    /// The height of the surface of a column that is nearest to `y`: up from there inside the
    /// ground, otherwise down.
    fn surface(&mut self, [x, y, z]: [i32; 3]) -> Option<i32> {
        if self.is_at([x, y, z]) {
            let above = (y + 1..=y + HEIGHT).find(|&y| !self.is_at([x, y, z]));
            return above.map(|above| above - 1);
        }
        (y - HEIGHT..y).rev().find(|&y| self.is_at([x, y, z]))
    }

    /// How many blocks lower than `y` the surface of another column lies, below 0 if it is higher.
    pub fn drop(&mut self, [x, y, z]: [i32; 3], [dx, dz]: [i32; 2]) -> i32 {
        let there = self.surface([x + dx, y, z + dz]);
        y - there.unwrap_or(y - HEIGHT)
    }

    /// How many blocks the surface at this block rises or falls per block, in the steepest of the
    /// eight directions, measured over `away` blocks, at most [`FARTHEST`].
    pub fn steepness(&mut self, at: [i32; 3], away: i32) -> f64 {
        let mut most = 0.0_f64;
        for (dz, dx) in [-away, 0, away]
            .into_iter()
            .flat_map(|dz| [-away, 0, away].map(|dx| (dz, dx)))
        {
            if (dx, dz) != (0, 0) {
                let drop = f64::from(self.drop(at, [dx, dz]));
                most = most.max(drop.abs() / f64::from(dx).hypot(f64::from(dz)));
            }
        }
        most
    }

    /// Tells for the ground in `set` how many blocks below its surface each block lies, and what
    /// `look` answers for that surface. Blocks whose surface is too far up are left out.
    pub fn below_surface<T: Copy>(
        &mut self,
        set: &BlockSet,
        mut look: impl FnMut(&mut Self, [i32; 3]) -> T,
        mut tell: impl FnMut(BlockIndex, i32, T),
    ) {
        if set.is_empty() {
            return;
        }
        for (z, x) in (0..16).flat_map(|z| (0..16).map(move |x| (z, x))) {
            // The highest block here of the ground that was looked at last, and its surface.
            let mut above: Option<(i32, Option<Surface<T>>)> = None;
            for y in (0..16).rev() {
                if !self.is_at([x, y, z]) {
                    above = None;
                    continue;
                }
                let (highest, seen) = above.get_or_insert((y, None));
                let block = BlockIndex::at(x, y, z);
                if !set.contains(block) {
                    continue;
                }
                let seen = seen.get_or_insert_with(|| {
                    let surface = if *highest < 15 {
                        Some(*highest)
                    } else {
                        self.surface([x, *highest, z])
                    };
                    surface.map(|surface| (surface, look(self, [x, surface, z])))
                });
                if let Some((surface, answer)) = *seen {
                    tell(block, surface - y, answer);
                }
            }
        }
    }
}
