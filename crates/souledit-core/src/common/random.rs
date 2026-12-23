//! Random numbers that depend only on a seed and a position, so the order in which blocks are
//! computed does not matter.

use super::pos::{BlockPos, SectionPos};
use super::section::BlockSet;

/// The odd number closest to 2^64 divided by the golden ratio: spreads neighbouring numbers over
/// the whole range.
const SPREAD: u64 = 0x9e37_79b9_7f4a_7c15;

/// A source of random numbers for positions.
#[derive(Clone, Copy, Debug)]
pub struct PositionRandom {
    seed: u64,
    /// For x, y and z: the bits of the coordinate that count, all or none.
    seen: [i32; 3],
}

/// Mixes a number so that each of its bits changes about half of the answer's (the last step of
/// `SplitMix64`).
pub(crate) const fn mix(mut n: u64) -> u64 {
    n = (n ^ n >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    n = (n ^ n >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
    n ^ n >> 31
}

/// The bits of a coordinate, widened.
const fn bits(n: i32) -> u64 {
    n.cast_unsigned() as u64
}

const fn seen(is_hidden: bool) -> i32 {
    if is_hidden { 0 } else { !0 }
}

impl PositionRandom {
    /// The source for a seed.
    pub const fn new(seed: u64) -> Self {
        Self {
            seed: mix(seed),
            seen: [!0; 3],
        }
    }

    /// The same numbers for all blocks that differ only along the hidden axes.
    #[must_use]
    pub const fn hiding(self, [x, y, z]: [bool; 3]) -> Self {
        Self {
            seen: [seen(x), seen(y), seen(z)],
            ..self
        }
    }

    /// Another source, independent of this one, for each number.
    #[must_use]
    pub const fn branch(self, number: u64) -> Self {
        Self {
            seen: self.seen,
            ..Self::new(self.seed ^ number.wrapping_mul(SPREAD))
        }
    }

    const fn row(self, y: i32, z: i32) -> u64 {
        let (y, z) = (y & self.seen[1], z & self.seen[2]);
        mix(self.seed ^ (bits(y) << 32 | bits(z)).wrapping_mul(SPREAD))
    }

    /// 64 random bits of a block.
    pub const fn at(self, pos: BlockPos) -> u64 {
        mix(self.row(pos.y, pos.z) ^ bits(pos.x & self.seen[0]).wrapping_mul(SPREAD))
    }

    /// Calls `each` for the rows along x with blocks in `set`: with the place of the first block
    /// and 32 random bits for each of the 16.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "each half serves one block"
    )]
    pub fn for_rows(self, at: SectionPos, set: &BlockSet, mut each: impl FnMut(usize, &[u32; 16])) {
        for (row, first) in set.rows(at) {
            let seed = self.row(first.y, first.z);
            let mut numbers = [0; 16];
            for (pair, two) in (0..8).zip(numbers.as_chunks_mut().0) {
                let random = mix(seed ^ bits(first.x >> 1 | pair).wrapping_mul(SPREAD));
                *two = [random as u32, (random >> 32) as u32];
            }
            if self.seen[0] == 0 {
                numbers = [mix(seed) as u32; 16];
            }
            each(row, &numbers);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_depend_on_seed_and_position_and_are_spread_evenly() {
        let random = PositionRandom::new(1);
        let at = SectionPos::new(-1, 2, 5);
        let numbers = |random: PositionRandom| {
            let mut seen = vec![0; 4096];
            random.for_rows(at, &BlockSet::FULL, |row, numbers| {
                seen[row..row + 16].copy_from_slice(numbers);
            });
            seen
        };
        let seen = numbers(random);
        assert_eq!(seen, numbers(random));
        for bit in 0..32 {
            let set = seen.iter().filter(|n| **n >> bit & 1 == 1).count();
            assert!((1900..2200).contains(&set), "bit {bit}: {set}");
            // Neighbours along each axis agree in half of the cases.
            for step in [1, 16, 256] {
                let same = |i: &usize| (seen[*i] ^ seen[*i + step]) >> bit & 1 == 0;
                let share = (0..4096 - step).filter(same).count() * 100 / (4096 - step);
                assert!((44..57).contains(&share), "bit {bit}, step {step}: {share}");
            }
        }
        for (axis, step) in [(0, 1), (1, 256), (2, 16)] {
            let mut hidden = [false; 3];
            hidden[axis] = true;
            let seen = numbers(random.hiding(hidden).branch(2));
            let along = |i: usize| i / step % 16;
            let same = |i: &usize| seen[*i] == seen[*i - along(*i) * step];
            assert!((0..4096).all(|i| same(&i)));
            assert!((0..4096).filter(|&i| seen[i] == seen[0]).count() < 20);
        }
        let other = numbers(random.branch(1));
        assert!(seen.iter().zip(other).all(|(one, other)| *one != other));
    }
}
