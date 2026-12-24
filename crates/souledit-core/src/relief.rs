//! Grey images that brushes press into the terrain or paint on it.

use std::fmt;

use crate::clipboard::put;
use crate::common::context::Tile;
use crate::common::pos::{BlockBox, BlockIndex, BlockPos, SectionPos};
use crate::common::random::PositionRandom;
use crate::common::section::{BlockSet, SectionContent};
use crate::common::state::{Direction, StateId};
use crate::mask::Mask;
use crate::op::Reach;
use crate::picture::{PictureError, PixelRows, ROWS_AT_ONCE, scaled};
use crate::world::OldWorld;

/// Images are kept with at most so many values along each side: finer than any brush.
const EDGE: u32 = 512;
/// How bright each place of a square is, from 0 to 1.
#[derive(Clone, PartialEq, Eq)]
pub struct Relief {
    size: [u32; 2],
    /// Row by row.
    values: Box<[u8]>,
}

/// Why there is no image.
#[derive(Debug)]
pub enum ReliefError {
    /// The file cannot be read.
    Picture(PictureError),
    /// The clipboard has no content or cannot be read.
    NoClipboard,
}

impl From<PictureError> for ReliefError {
    fn from(error: PictureError) -> Self {
        Self::Picture(error)
    }
}

/// Adds up the values that fall on the same place of a smaller image.
#[derive(Debug)]
struct Shrinking {
    from: [u32; 2],
    to: [u32; 2],
    sums: Vec<(u32, u32)>,
}

impl Shrinking {
    fn new(from: [u32; 2]) -> Self {
        let to = from.map(|n| n.clamp(1, EDGE));
        Self {
            from,
            to,
            sums: vec![(0, 0); (to[0] * to[1]) as usize],
        }
    }

    fn add(&mut self, [x, y]: [u32; 2], value: u8) {
        let along = |axis: usize, at: u32| scaled(at, self.from[axis], self.to[axis]);
        let place = along(1, y) * self.to[0] + along(0, x);
        if let Some((sum, count)) = self.sums.get_mut(place as usize) {
            *sum += u32::from(value);
            *count += 1;
        }
    }

    fn finish(self) -> Relief {
        let mean = |(sum, count): (u32, u32)| {
            u8::try_from((sum + count / 2) / count.max(1)).unwrap_or(u8::MAX)
        };
        Relief {
            size: self.to,
            values: self.sums.into_iter().map(mean).collect(),
        }
    }
}

impl Relief {
    /// White everywhere.
    pub fn flat() -> Self {
        Self {
            size: [1, 1],
            values: Box::new([u8::MAX]),
        }
    }

    /// The brightness between -1 and 1 along both axes, between two values a mixture of them. 0
    /// outside.
    pub fn at(&self, along: [f64; 2]) -> f64 {
        if along.iter().any(|n| n.abs() > 1.0) {
            return 0.0;
        }
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "between 0 and the size of the image"
        )]
        let place = |axis: usize| {
            let last = self.size[axis] - 1;
            let at = f64::midpoint(along[axis], 1.0) * f64::from(self.size[axis]) - 0.5;
            let at = at.clamp(0.0, f64::from(last));
            let low = at as u32;
            (low, (low + 1).min(last), at - f64::from(low))
        };
        let ((west, east, x), (north, south, y)) = (place(0), place(1));
        let value = |x: u32, y: u32| f64::from(self.values[(y * self.size[0] + x) as usize]);
        let row = |y| value(west, y) * (1.0 - x) + value(east, y) * x;
        (row(north) * (1.0 - y) + row(south) * y) / f64::from(u8::MAX)
    }
}

impl fmt::Debug for Relief {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Relief").field(&self.size).finish()
    }
}

/// An image on its way into the memory.
pub enum ReliefReading {
    /// A PNG file.
    Png(Box<PngReading>),
    /// The heights of the blocks of a clipboard.
    Tile(Box<TileReading>),
}

/// A PNG file that is read row by row.
#[derive(Debug)]
pub struct PngReading {
    rows: PixelRows,
    shrinking: Shrinking,
}

/// A box of blocks whose heights are read chunk by chunk.
pub struct TileReading {
    tile: Box<dyn Tile>,
    /// The chunks, by their numbers along x and z.
    chunks: Box<dyn Iterator<Item = [i32; 2]> + Send>,
    shrinking: Shrinking,
}

impl fmt::Debug for ReliefReading {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ReliefReading")
    }
}

impl fmt::Debug for TileReading {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TileReading")
    }
}

impl ReliefReading {
    /// Begins to read a PNG file.
    pub fn png(rows: PixelRows) -> Self {
        let shrinking = Shrinking::new(rows.size());
        Self::Png(Box::new(PngReading { rows, shrinking }))
    }

    /// Begins to read the heights of the blocks of a tile: the highest layer is white. What is not
    /// part of the tile, such as air, is black.
    pub fn tile(tile: Box<dyn Tile>) -> Self {
        let [width, _, depth] = tile.size();
        let last = |n: u32| i32::try_from((n - 1) >> 4).unwrap_or(0);
        let (east, south) = (last(width), last(depth));
        Self::Tile(Box::new(TileReading {
            tile,
            chunks: Box::new((0..=south).flat_map(move |z| (0..=east).map(move |x| [x, z]))),
            shrinking: Shrinking::new([width, depth]),
        }))
    }

    /// Goes on for a millisecond or two. Answers the image once it is there. After that, and after
    /// an error, there is nothing more to do.
    pub fn step(&mut self) -> Result<Option<Relief>, ReliefError> {
        let (is_over, shrinking) = match self {
            Self::Png(png) => (png.step()?, &mut png.shrinking),
            Self::Tile(tile) => (tile.step()?, &mut tile.shrinking),
        };
        if !is_over {
            return Ok(None);
        }
        let shrinking = std::mem::replace(shrinking, Shrinking::new([1, 1]));
        Ok(Some(shrinking.finish()))
    }
}

impl PngReading {
    fn step(&mut self) -> Result<bool, ReliefError> {
        let shrinking = &mut self.shrinking;
        for _ in 0..ROWS_AT_ONCE {
            let is_more = self.rows.read_row(|at, pixel| {
                let [red, green, blue, alpha] = pixel.map(u32::from);
                // As bright as the eye sees it, on a black ground.
                let grey = (red * 299 + green * 587 + blue * 114 + 500) / 1000;
                shrinking.add(at, u8::try_from(grey * alpha / 255).unwrap_or(u8::MAX));
            })?;
            if !is_more {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

impl TileReading {
    /// The highest blocks of the columns of one chunk.
    fn step(&mut self) -> Result<bool, ReliefError> {
        let Some([x, z]) = self.chunks.next() else {
            return Ok(true);
        };
        let [width, height, depth] = self.tile.size();
        let whole = |n: u32| i32::try_from(n - 1).unwrap_or(i32::MAX);
        let zero = BlockPos::new(0, 0, 0);
        let area = BlockBox::new(
            zero,
            BlockPos::new(whole(width), whole(height), whole(depth)),
        );
        let mut tops = [0_u32; 256];
        for y in area.section_heights() {
            let at = SectionPos::new(x, y, z);
            let mut content = SectionContent::keep(y);
            let set = BlockSet::from_box(at, &area);
            put(&*self.tile, zero, (at, &set), &mut content)
                .map_err(|_| ReliefError::NoClipboard)?;
            // From the bottom up, so the highest one of a column stays.
            let blocks = content.blocks.blocks_where(|state| state != StateId::KEEP);
            for block in blocks.iter() {
                tops[block.get() & 255] = at.block(block).y.unsigned_abs() + 1;
            }
        }
        for z_in in 0..16 {
            for x_in in 0..16 {
                let column = [x * 16 + x_in, z * 16 + z_in].map(i32::unsigned_abs);
                if column[0] < width && column[1] < depth {
                    let top = tops[BlockIndex::at(x_in, 0, z_in).get()];
                    let value = u64::from(top) * 255 / u64::from(height);
                    self.shrinking
                        .add(column, u8::try_from(value).unwrap_or(u8::MAX));
                }
            }
        }
        Ok(false)
    }
}

/// An image that lies on the blocks around one of them, as large as a brush.
#[derive(Clone, Debug)]
pub struct Print {
    relief: std::sync::Arc<Relief>,
    center: BlockPos,
    radius: f64,
    /// Sine and cosine of the angle it is turned by.
    turn: (f64, f64),
}

impl Print {
    /// Lays an image around a block, turned clockwise by so many degrees.
    pub fn new(
        relief: std::sync::Arc<Relief>,
        (center, radius): (BlockPos, f64),
        degrees: f64,
    ) -> Self {
        Self {
            relief,
            center,
            radius,
            turn: degrees.to_radians().sin_cos(),
        }
    }

    fn at(&self, [right, down]: [i32; 2]) -> f64 {
        let edge = self.radius + 0.5;
        let [right, down] = [right, down].map(|n| f64::from(n) / edge);
        let (sin, cos) = self.turn;
        self.relief
            .at([right * cos + down * sin, down * cos - right * sin])
    }

    /// How bright it is on a column, the upper edge of the image lying in the north.
    pub fn from_above(&self, x: i32, z: i32) -> f64 {
        self.at([x - self.center.x, z - self.center.z])
    }

    /// How bright it is on a block, looked at from one of its sides.
    pub fn from_side(&self, at: BlockPos, side: Direction) -> f64 {
        let (x, y, z) = (
            at.x - self.center.x,
            at.y - self.center.y,
            at.z - self.center.z,
        );
        self.at(match side {
            Direction::Up | Direction::Down => [x, z],
            Direction::South => [x, -y],
            Direction::North => [-x, -y],
            Direction::East => [-z, -y],
            Direction::West => [z, -y],
        })
    }
}

/// Takes blocks where an image is bright: the brighter, the more likely.
#[derive(Clone, Debug)]
pub struct Stencil {
    /// The image.
    pub print: Print,
    /// The side it is looked at from.
    pub side: Direction,
    /// White has this chance.
    pub strength: f64,
    /// Whether only white counts, and all of it.
    pub only_white: bool,
    /// Decides about each block.
    pub random: PositionRandom,
}

impl Mask for Stencil {
    fn reach(&self) -> Reach {
        Reach::NONE
    }

    fn retain(&self, at: SectionPos, _: &dyn OldWorld, set: &mut BlockSet) {
        let is_taken = |at: BlockPos| {
            let bright = self.print.from_side(at, self.side);
            if self.only_white {
                return bright > 0.998;
            }
            #[allow(clippy::cast_precision_loss, reason = "32 bits")]
            let number = (self.random.at(at) >> 32) as f64 / f64::from(u32::MAX);
            bright > 0.0 && number <= bright * self.strength
        };
        *set = set
            .iter()
            .filter(|&block| is_taken(at.block(block)))
            .collect();
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;
    use std::sync::Arc;

    use png::ColorType;

    use crate::sim::png_of;

    use super::*;

    fn read(bytes: Vec<u8>) -> Relief {
        let rows = PixelRows::open(Box::new(Cursor::new(bytes)), 4096).unwrap();
        let mut reading = ReliefReading::png(rows);
        loop {
            if let Some(relief) = reading.step().unwrap() {
                return relief;
            }
        }
    }

    #[test]
    fn images_become_grey_and_small() {
        let relief = read(png_of([2, 1], ColorType::Grayscale, &[0, 255]));
        let bright = |at: [f64; 2]| relief.at(at);
        assert!(bright([-0.6, 0.0]).abs() < 1e-9 && (bright([0.6, 0.9]) - 1.0).abs() < 1e-9);
        assert!((bright([0.0, 0.0]) - 0.5).abs() < 1e-9);
        assert!(bright([1.1, 0.0]).abs() < 1e-9);
        // Green is brighter than blue, and nothing is seen of what is transparent.
        let pixels = [0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 0];
        let relief = read(png_of([3, 1], ColorType::Rgba, &pixels));
        assert_eq!(*relief.values, [150, 29, 0]);
        let white = vec![255; 2000 * 3];
        let relief = read(png_of([2000, 3], ColorType::Grayscale, &white));
        assert_eq!((relief.size, relief.values[5]), ([512, 3], 255));
    }

    #[test]
    fn a_print_turns_clockwise_and_shows_on_every_side() {
        let relief = Relief {
            size: [1, 2],
            values: Box::new([255, 0]),
        };
        let center = BlockPos::new(5, 64, 5);
        let print = |degrees| Print::new(Arc::new(relief.clone()), (center, 4.0), degrees);
        let is_white = |bright: f64| bright > 0.8;
        // The upper half is white, so the north.
        assert!(is_white(print(0.0).from_above(5, 2)) && !is_white(print(0.0).from_above(5, 8)));
        assert!(is_white(print(90.0).from_above(8, 5)) && !is_white(print(90.0).from_above(2, 5)));
        for side in [Direction::North, Direction::West] {
            assert!(is_white(
                print(0.0).from_side(center.offset([0, 3, 0]), side)
            ));
        }
        assert!(print(0.0).from_above(5, 0).abs() < 1e-9);
    }
}
