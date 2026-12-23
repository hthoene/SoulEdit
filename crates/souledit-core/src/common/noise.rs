//! Smooth random numbers in space: functions of a seed and a place, so the order in which blocks
//! are computed does not matter.

use super::pos::BlockPos;
use super::random::PositionRandom;

/// The most octaves that are added up; finer ones could not be seen.
pub const MAX_OCTAVES: u32 = 30;

/// Directions to the middles of a cube's edges, which are evenly spread. Four occur twice to make
/// them sixteen.
const GRADIENTS: [[f64; 3]; 16] = [
    [1.0, 1.0, 0.0],
    [-1.0, 1.0, 0.0],
    [1.0, -1.0, 0.0],
    [-1.0, -1.0, 0.0],
    [1.0, 0.0, 1.0],
    [-1.0, 0.0, 1.0],
    [1.0, 0.0, -1.0],
    [-1.0, 0.0, -1.0],
    [0.0, 1.0, 1.0],
    [0.0, -1.0, 1.0],
    [0.0, 1.0, -1.0],
    [0.0, -1.0, -1.0],
    [1.0, 1.0, 0.0],
    [-1.0, 1.0, 0.0],
    [0.0, -1.0, 1.0],
    [0.0, -1.0, -1.0],
];

/// The cell a place is in, and the place within it.
fn cell(at: [f64; 3]) -> ([i32; 3], [f64; 3]) {
    #[allow(
        clippy::cast_possible_truncation,
        reason = "a cast to a smaller number stops at its limits"
    )]
    let cell = at.map(|v| v.floor() as i32);
    (cell, at.map(|v| v - v.floor()))
}

fn neighbor(cell: [i32; 3], step: [i32; 3]) -> BlockPos {
    let [x, y, z] = [0, 1, 2].map(|axis| cell[axis].wrapping_add(step[axis]));
    BlockPos::new(x, y, z)
}

/// Gradient noise after Ken Perlin ("Improving Noise", 2002): about -1 to 1, and 0 at whole
/// coordinates.
pub fn gradient(random: PositionRandom, at: [f64; 3]) -> f64 {
    let (cell, [x, y, z]) = cell(at);
    let corner = |dx: i32, dy: i32, dz: i32| {
        let direction = random.at(neighbor(cell, [dx, dy, dz])) >> 60;
        #[allow(clippy::cast_possible_truncation, reason = "four bits")]
        let [gx, gy, gz] = GRADIENTS[direction as usize];
        gx * (x - f64::from(dx)) + gy * (y - f64::from(dy)) + gz * (z - f64::from(dz))
    };
    // First and second derivative are 0 at both ends, so no edges show between cells.
    let ease = |t: f64| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let mix = |t: f64, a: f64, b: f64| a + t * (b - a);
    let (along_x, along_y, along_z) = (ease(x), ease(y), ease(z));
    let edge = |dy, dz| mix(along_x, corner(0, dy, dz), corner(1, dy, dz));
    let side = |dz| mix(along_y, edge(0, dz), edge(1, dz));
    mix(along_z, side(0), side(1))
}

/// Several gradient noises on top of each other, each twice as fine as the one before and
/// `persistence` times as strong.
pub fn perlin(seed: u64, at: [f64; 3], octaves: u32, persistence: f64) -> f64 {
    let random = PositionRandom::new(seed);
    let (mut sum, mut strength, mut scale) = (0.0, 1.0, 1.0);
    for octave in 0..octaves.min(MAX_OCTAVES) {
        let layer = random.branch(u64::from(octave));
        sum += strength * gradient(layer, at.map(|v| v * scale));
        strength *= persistence;
        scale *= 2.0;
    }
    sum
}

/// Sharp ridges like those of mountains, -1 to 1: noise folded at 0, where each octave is only
/// strong where the one before was high.
pub fn ridged(seed: u64, at: [f64; 3], octaves: u32) -> f64 {
    let random = PositionRandom::new(seed);
    let (mut sum, mut most, mut weight, mut scale) = (0.0, 0.0, 1.0, 1.0);
    let mut strength = 1.0;
    for octave in 0..octaves.min(MAX_OCTAVES) {
        let layer = random.branch(u64::from(octave));
        let fold = 1.0 - gradient(layer, at.map(|v| v * scale)).abs();
        let ridge = fold.max(0.0).powi(2) * weight;
        sum += ridge * strength;
        most += strength;
        weight = (ridge * 2.0).clamp(0.0, 1.0);
        strength *= 0.5;
        scale *= 2.0;
    }
    if most == 0.0 {
        return 0.0;
    }
    sum / most * 2.0 - 1.0
}

/// Cells around random points, one in each unit cube: every place has the number of the nearest
/// point, -1 to 1.
pub fn voronoi(seed: u64, at: [f64; 3]) -> f64 {
    let random = PositionRandom::new(seed);
    let (cell, inside) = cell(at);
    // The point of the own cube is at most this far away, so farther cubes need no look.
    let (mut nearest, mut value) = (f64::INFINITY, 0.0);
    let mut look = |step: [i32; 3]| {
        let gap = |axis: usize| {
            let from = f64::from(step[axis]);
            (from - inside[axis])
                .max(inside[axis] - from - 1.0)
                .max(0.0)
        };
        if gap(0).powi(2) + gap(1).powi(2) + gap(2).powi(2) >= nearest {
            return;
        }
        let bits = random.at(neighbor(cell, step));
        let part = |shift: u32| {
            #[allow(clippy::cast_precision_loss, reason = "21 bits")]
            let part = (bits >> shift & 0x1f_ffff) as f64;
            part / 2_097_152.0
        };
        let away = |axis: usize, part: f64| (f64::from(step[axis]) + part - inside[axis]).powi(2);
        let distance = away(0, part(0)) + away(1, part(21)) + away(2, part(42));
        if distance < nearest {
            nearest = distance;
            value = part(11) * 2.0 - 1.0;
        }
    };
    look([0; 3]);
    for y in -2..=2 {
        for z in -2..=2 {
            for x in -2..=2 {
                if [x, y, z] != [0; 3] {
                    look([x, y, z]);
                }
            }
        }
    }
    value
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::testing::Rng;

    fn places() -> impl Iterator<Item = [f64; 3]> {
        let mut rng = Rng::new(5);
        (0..20_000).map(move |_| [(); 3].map(|()| f64::from(rng.below(1 << 20)) / 4096.0 - 128.0))
    }

    #[test]
    fn noise_stays_in_its_range_and_fills_it() {
        type Noise = fn([f64; 3]) -> f64;
        let noises: [(Noise, f64); 3] = [
            (|at| perlin(1, at, 1, 0.5), 0.6),
            (|at| ridged(1, at, 4), 0.6),
            (|at| voronoi(1, at), 0.9),
        ];
        for (noise, reached) in noises {
            let (mut low, mut high) = (0.0_f64, 0.0_f64);
            for at in places() {
                let value = noise(at);
                low = low.min(value);
                high = high.max(value);
            }
            assert!(low >= -1.1 && high <= 1.1, "{low} to {high}");
            assert!(low < -reached && high > reached, "{low} to {high}");
        }
    }

    #[test]
    fn gradient_noise_has_no_jumps_and_depends_on_the_seed() {
        for at in places().take(2000) {
            let near = at.map(|v| v + 1e-6);
            assert!((perlin(1, at, 3, 0.5) - perlin(1, near, 3, 0.5)).abs() < 1e-4);
        }
        let differ =
            |at: &[f64; 3]| perlin(1, *at, 1, 0.5).to_bits() != perlin(2, *at, 1, 0.5).to_bits();
        assert!(places().take(100).filter(differ).count() > 90);
    }

    #[test]
    fn any_coordinate_gives_an_answer() {
        for v in [f64::NAN, f64::INFINITY, -1e300, 1e300] {
            for at in [[v, 0.5, 0.5], [0.5, v, v]] {
                let _ = (perlin(1, at, 40, 2.0), ridged(1, at, 40), voronoi(1, at));
            }
        }
    }
}
