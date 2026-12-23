//! Lines that show a region.

use std::f64::consts::TAU;

/// A line between two points in the world; whole numbers are the edges of blocks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    /// One end (x, y, z).
    pub from: [f64; 3],
    /// The other end.
    pub to: [f64; 3],
}

/// The lines around a body with the same `corners` (x, z) at every height, with every
/// `upright`-th of its vertical edges.
pub(super) fn prism(corners: &[[f64; 2]], low: f64, high: f64, upright: usize) -> Vec<Line> {
    let line = |a: [f64; 2], from, b: [f64; 2], to| Line {
        from: [a[0], from, a[1]],
        to: [b[0], to, b[1]],
    };
    let next = corners.iter().cycle().skip(1);
    let mut lines = Vec::with_capacity(corners.len() * 2 + corners.len().div_ceil(upright));
    for (&a, &b) in corners.iter().zip(next) {
        lines.extend([line(a, low, b, low), line(a, high, b, high)]);
    }
    lines.extend(
        corners
            .iter()
            .step_by(upright)
            .map(|&a| line(a, low, a, high)),
    );
    lines
}

/// Points of the ellipse with the half axes `u` and `v`.
pub(super) fn ring<const N: usize>(
    middle: [f64; N],
    u: [f64; N],
    v: [f64; N],
) -> impl Iterator<Item = [f64; N]> + Clone {
    (0..32_u8).map(move |step| {
        let (sin, cos) = (f64::from(step) / 32.0 * TAU).sin_cos();
        std::array::from_fn(|i| middle[i] + u[i] * cos + v[i] * sin)
    })
}

/// The lines of a [`ring`].
pub(super) fn ring_lines(middle: [f64; 3], u: [f64; 3], v: [f64; 3]) -> impl Iterator<Item = Line> {
    let next = ring(middle, u, v).cycle().skip(1);
    ring(middle, u, v)
        .zip(next)
        .map(|(from, to)| Line { from, to })
}
