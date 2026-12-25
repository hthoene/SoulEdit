//! Shapes: which blocks lie inside, and how clicks make a selection of them.
//!
//! [`Shape`] answers for whole sections and is all an edit needs. [`Region`] adds what a player
//! wants to know about a selection. [`Selection`] holds the clicked points and their changes; it
//! makes a [`Region`] when one is asked for. A new kind of selection is a file here and its line
//! in the list below.

mod cone;
mod disc;
mod hull;
mod joined;
mod outline;
mod path;
mod pyramid;
mod rock;
mod round;
mod rows;
mod selection;
mod shell;
mod sides;
mod tapered;

use std::fmt::Debug;

use super::pos::{BlockBox, ChunkPos, SectionPos};
use super::section::BlockSet;

pub use cone::Cone;
pub use convex::ConvexSelection;
pub use cuboid::CuboidSelection;
pub use cylinder::{Cylinder, CylinderSelection};
pub use disc::Disc;
pub use ellipsoid::{Ellipsoid, EllipsoidSelection};
pub use extend::ExtendSelection;
pub use fuzzy::{FoundBlocks, FuzzySelection};
pub use hull::Hull;
pub use joined::{Joined, Outline};
pub use outline::Line;
pub use path::{Bend, Path, bent, hanging};
pub use polygon::{Polygon, PolygonSelection};
pub use pyramid::Pyramid;
pub use rock::Rock;
pub use selection::{Click, SelectionError};
pub use shell::Shell;
pub use sides::{Along, Sides};
pub use sphere::SphereSelection;
pub use tapered::Tapered;

/// A set of blocks described by a rule instead of a list, asked section by section.
pub trait Shape: Debug + Send + Sync {
    /// A box around all its blocks, as small as is easy to tell.
    fn bounds(&self) -> BlockBox;

    /// The chunks it touches, for a shape that may leave most of its box empty.
    fn chunks(&self) -> Option<Vec<ChunkPos>> {
        None
    }

    /// The blocks of `section` inside the shape. Sections all inside or all outside are the most
    /// frequent ones and should be recognised first.
    fn blocks_in(&self, section: SectionPos) -> BlockSet;
}

/// A shape somebody can select: it has a size and an outline.
pub trait Region: Shape {
    /// The number of blocks. Exact for usual sizes; where counting would take more than a few
    /// milliseconds it is estimated closely.
    fn volume(&self) -> u64;

    /// Lines that show the shape, at most a few hundred whatever its size.
    fn outline(&self) -> Vec<Line>;

    /// Whether it has more than `limit` blocks. Mostly answered from the bounds alone.
    fn exceeds(&self, limit: u64) -> bool {
        self.bounds().volume() > limit && self.volume() > limit
    }
}

selection::selections! {
    /// A box between two corners.
    Cuboid: cuboid::CuboidSelection = "cuboid", [];
    /// A box that grows to include each further point.
    Extend: extend::ExtendSelection = "extend", [];
    /// A polygon seen from above, with a height range.
    Polygon: polygon::PolygonSelection = "poly", [];
    /// An ellipsoid around a centre.
    Ellipsoid: ellipsoid::EllipsoidSelection = "ellipsoid", [];
    /// A sphere around a centre.
    Sphere: sphere::SphereSelection = "sphere", [];
    /// An upright cylinder around a centre.
    Cylinder: cylinder::CylinderSelection = "cyl", [];
    /// The convex hull of any number of points.
    Convex: convex::ConvexSelection = "convex", ["hull", "polyhedron"];
    /// Connected blocks found from a clicked one.
    Fuzzy: fuzzy::FuzzySelection = "fuzzy", [];
}

#[cfg(test)]
mod tests;
