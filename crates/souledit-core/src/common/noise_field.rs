//! Noise over the blocks of a section, for patterns and masks.

use std::ops::RangeInclusive;

use super::coordinates::Coordinates;
use super::noise::{Gradient, ridges, simplex, voronoi};
use super::pos::SectionPos;
use super::random::PositionRandom;
use super::section::BlockSet;
use crate::parse::{ParseError, Reader};

/// The kinds of noise.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Noise {
    /// Round patches.
    Simplex,
    /// Patches that follow the axes a little.
    Perlin,
    /// Cells with straight borders, each with one value.
    Voronoi,
    /// Winding ridges.
    Ridged,
}

/// Octaves of [`Noise::Ridged`]: finer ones are smaller than a block at most scales.
const OCTAVES: u64 = 4;

/// Coordinates at which gradient noise has no value of its own lie on whole numbers; this moves
/// them away from the blocks.
const BESIDE: [f64; 3] = [0.37, 0.59, 0.71];

/// The scales a text may give. Below them nothing is left of the patches.
const SCALES: RangeInclusive<f64> = 0.01..=1_000_000.0;
const DEFAULT_SCALE: f64 = 10.0;

/// How many steps [`Noise::levels`] has.
const STEPS: usize = 32;

/// A noise with its scale and place.
#[derive(Clone, Copy, Debug)]
pub struct NoiseField {
    /// Its kind.
    pub noise: Noise,
    /// Where its values come from.
    pub random: PositionRandom,
    /// How many blocks a patch is wide, about.
    pub scale: f64,
    /// The coordinates it counts in.
    pub coordinates: Coordinates,
}

impl Noise {
    /// The values below which 0/32, 1/32, ... 32/32 of all places lie. Measured, see the test. The
    /// two at the ends are such that 1/64 lie below the middle between them and the next.
    const fn levels(self) -> Option<&'static [f64; STEPS + 1]> {
        match self {
            Self::Simplex => Some(&SIMPLEX),
            Self::Perlin => Some(&PERLIN),
            Self::Ridged => Some(&RIDGED),
            Self::Voronoi => None,
        }
    }

    /// The value below which this share of all places lies, 0 to 1.
    pub fn limit(self, share: f64) -> f64 {
        if share <= 0.0 {
            return f64::NEG_INFINITY;
        } else if share >= 1.0 {
            return f64::INFINITY;
        }
        let Some(levels) = self.levels() else {
            return share * 2.0 - 1.0;
        };
        #[allow(clippy::cast_precision_loss, reason = "a small number")]
        let step = share * STEPS as f64;
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "between 0 and the number of steps"
        )]
        let below = step as usize;
        levels[below] + step.fract() * (levels[below + 1] - levels[below])
    }
}

impl NoiseField {
    /// Reads the scale, which can be left out: `[10]`.
    pub(crate) fn read(reader: &mut Reader<'_>, noise: Noise) -> Result<Self, ParseError> {
        let scale = if reader.is_number_next() {
            reader.bracket(|r| r.number(SCALES))?
        } else {
            DEFAULT_SCALE
        };
        let context = reader.context();
        Ok(Self {
            noise,
            random: context.noise(),
            scale,
            coordinates: context.coordinates(),
        })
    }

    /// Calls `each` for the rows along x with blocks in `set`: with the place of the first block
    /// and the values of the 16.
    pub fn for_rows(&self, at: SectionPos, set: &BlockSet, each: impl FnMut(usize, &[f64; 16])) {
        let random = self.random;
        match self.noise {
            Noise::Simplex => self.rows(at, set, |at| simplex(random, at), each),
            Noise::Perlin => {
                let mut noise = Gradient::new(random);
                self.rows(at, set, |at| noise.at(at), each);
            }
            Noise::Voronoi => self.rows(at, set, |at| voronoi(random, at), each),
            Noise::Ridged => {
                let mut octaves: Vec<_> = (0..OCTAVES)
                    .map(|octave| Gradient::new(random.branch(octave)))
                    .collect();
                let mut noise = |at| {
                    let octaves = octaves.iter_mut();
                    ridges(octaves.map(|octave| |at| octave.at(at)), at)
                };
                self.rows(at, set, &mut noise, each);
            }
        }
    }

    fn rows(
        &self,
        at: SectionPos,
        set: &BlockSet,
        mut noise: impl FnMut([f64; 3]) -> f64,
        mut each: impl FnMut(usize, &[f64; 16]),
    ) {
        let mut axes = self.coordinates.of(at).into_iter().zip(BESIDE);
        let mut next = || {
            let (all, beside) = axes.next().unwrap_or_default();
            all.map(|own| f64::from(own) / self.scale + beside)
        };
        let (xs, ys, zs) = (next(), next(), next());
        for (row, _) in set.rows(at) {
            let (y, z) = (ys[row >> 8], zs[row >> 4 & 15]);
            each(row, &xs.map(|x| noise([x, y, z])));
        }
    }
}

const SIMPLEX: [f64; STEPS + 1] = [
    -0.909, -0.740, -0.622, -0.533, -0.460, -0.398, -0.345, -0.299, -0.257, -0.219, -0.184, -0.150,
    -0.117, -0.087, -0.057, -0.028, 0.002, 0.031, 0.060, 0.090, 0.121, 0.153, 0.187, 0.222, 0.260,
    0.302, 0.348, 0.401, 0.462, 0.535, 0.624, 0.741, 0.909,
];
const PERLIN: [f64; STEPS + 1] = [
    -0.615, -0.495, -0.422, -0.366, -0.322, -0.285, -0.253, -0.223, -0.195, -0.167, -0.141, -0.116,
    -0.091, -0.067, -0.043, -0.021, 0.001, 0.023, 0.045, 0.069, 0.093, 0.117, 0.142, 0.168, 0.196,
    0.224, 0.254, 0.286, 0.322, 0.366, 0.421, 0.495, 0.614,
];
const RIDGED: [f64; STEPS + 1] = [
    -0.751, -0.561, -0.430, -0.333, -0.254, -0.186, -0.126, -0.073, -0.026, 0.017, 0.057, 0.094,
    0.128, 0.160, 0.190, 0.219, 0.247, 0.275, 0.302, 0.328, 0.355, 0.382, 0.409, 0.436, 0.464,
    0.494, 0.525, 0.557, 0.593, 0.633, 0.679, 0.742, 0.839,
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::pos::BlockIndex;

    const ALL: [Noise; 4] = [Noise::Simplex, Noise::Perlin, Noise::Voronoi, Noise::Ridged];

    /// Sorted values of sections far from each other.
    fn values(noise: Noise, seed: u64) -> Vec<f64> {
        let field = NoiseField {
            noise,
            random: PositionRandom::new(seed),
            scale: 7.3,
            coordinates: Coordinates::WORLD,
        };
        // Every fourth row in both directions: those between them are much like these.
        let rows: BlockSet = BlockIndex::all()
            .filter(|b| b.get() >> 4 & 0x33 == 0)
            .collect();
        let mut values = Vec::new();
        for number in 0..800 {
            let at = SectionPos::new(number * 5, number % 20 * 3, number % 37 * 7);
            field.for_rows(at, &rows, |_, row| values.extend_from_slice(row));
        }
        values.sort_unstable_by(f64::total_cmp);
        values
    }

    #[test]
    fn limits_divide_the_places_by_their_shares() {
        let mut wrong = Vec::new();
        for noise in ALL {
            let values = values(noise, 4);
            let part = |of: usize, all: usize| values[(values.len() - 1) * of / all];
            let mut found: Vec<_> = (0..=STEPS).map(|step| part(step, STEPS)).collect();
            // The few values at the ends lie far apart.
            found[0] = 2.0 * part(1, 2 * STEPS) - found[1];
            found[STEPS] = 2.0 * part(2 * STEPS - 1, 2 * STEPS) - found[STEPS - 1];
            for share in [0.0, 0.02, 0.1, 0.33, 0.5, 0.75, 0.96, 1.0] {
                let limit = noise.limit(share);
                let below = values.partition_point(|&value| value < limit);
                #[allow(clippy::cast_precision_loss, reason = "a few millions")]
                let part = below as f64 / values.len() as f64;
                if (part - share).abs() > 0.01 {
                    wrong.push(format!(
                        "{noise:?}: {part} instead of {share}; measured {found:.3?}"
                    ));
                }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
}
