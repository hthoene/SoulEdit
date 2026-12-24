//! Grey images that brushes press into the terrain or paint on it.

use std::fmt;
use std::io::{BufReader, Read, Seek};

use png::{ColorType, Decoder, DecodingError, Limits, Reader, Transformations};

use crate::clipboard::put;
use crate::common::context::Tile;
use crate::common::pos::{BlockBox, BlockIndex, BlockPos, SectionPos};
use crate::common::random::PositionRandom;
use crate::common::section::{BlockSet, SectionContent};
use crate::common::state::{Direction, StateId};
use crate::mask::Mask;
use crate::op::Reach;
use crate::world::OldWorld;

/// Images are kept with at most so many values along each side: finer than any brush.
const EDGE: u32 = 512;
/// The rows of an image that are read in one step.
const ROWS_AT_ONCE: usize = 64;
/// The bytes that reading an image may take.
const MOST_BYTES: usize = 64 << 20;

/// How bright each place of a square is, from 0 to 1.
#[derive(Clone, PartialEq, Eq)]
pub struct Relief {
    size: [u32; 2],
    /// Row by row.
    values: Box<[u8]>,
}

/// Why an image could not be read.
#[derive(Debug)]
pub enum ReliefError {
    /// It is no image of this kind or is damaged, or the file cannot be read; the reason.
    Damaged(String),
    /// It has more pixels along a side than allowed.
    TooLarge([u32; 2]),
    /// The clipboard has no content or cannot be read.
    NoClipboard,
}

impl From<DecodingError> for ReliefError {
    fn from(error: DecodingError) -> Self {
        Self::Damaged(error.to_string())
    }
}

/// Adds up the values that fall on the same place of a smaller image.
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
        let along = |axis: usize, at: u32| {
            let place = u64::from(at) * u64::from(self.to[axis]) / u64::from(self.from[axis]);
            u32::try_from(place).unwrap_or(0)
        };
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

/// A file that holds an image.
pub trait ImageFile: Read + Seek + Send {}

impl<F: Read + Seek + Send> ImageFile for F {}

/// An image on its way into the memory.
pub enum ReliefReading {
    /// A PNG file.
    Png(Box<PngReading>),
    /// The heights of the blocks of a clipboard.
    Tile(Box<TileReading>),
}

/// A PNG file that is read row by row.
pub struct PngReading {
    reader: Reader<BufReader<Box<dyn ImageFile>>>,
    channels: usize,
    /// Where the pixels of each row lie: the row, the first column and the step to the next one.
    rows: Box<dyn Iterator<Item = [u32; 3]> + Send>,
    shrinking: Shrinking,
}

/// A box of blocks whose heights are read chunk by chunk.
pub struct TileReading {
    tile: Box<dyn Tile>,
    /// The chunks, by their numbers along x and z.
    chunks: Box<dyn Iterator<Item = [i32; 2]> + Send>,
    shrinking: Shrinking,
}

/// The rows of an image in the order in which they stand in the file, each with its first column
/// and the step to the next one.
fn rows(
    [width, height]: [u32; 2],
    is_interlaced: bool,
) -> Box<dyn Iterator<Item = [u32; 3]> + Send> {
    /// The first row and column and the steps of the seven passes of an interlaced image.
    const PASSES: [[u32; 4]; 7] = [
        [0, 8, 0, 8],
        [0, 8, 4, 8],
        [4, 8, 0, 4],
        [0, 4, 2, 4],
        [2, 4, 0, 2],
        [0, 2, 1, 2],
        [1, 2, 0, 1],
    ];
    if !is_interlaced {
        return Box::new((0..height).map(|y| [y, 0, 1]));
    }
    let passes = PASSES.into_iter().filter(move |pass| pass[2] < width);
    Box::new(passes.flat_map(move |[first, down, x, across]| {
        let rows = (first..height).step_by(down as usize);
        rows.map(move |y| [y, x, across])
    }))
}

impl fmt::Debug for ReliefReading {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ReliefReading")
    }
}

impl fmt::Debug for PngReading {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PngReading")
    }
}

impl fmt::Debug for TileReading {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TileReading")
    }
}

impl ReliefReading {
    /// Begins to read a PNG file with at most so many pixels along each side.
    pub fn png(file: Box<dyn ImageFile>, most: u32) -> Result<Self, ReliefError> {
        let limits = Limits { bytes: MOST_BYTES };
        let mut decoder = Decoder::new_with_limits(BufReader::new(file), limits);
        decoder.set_transformations(Transformations::normalize_to_color8());
        decoder.set_ignore_text_chunk(true);
        decoder.set_ignore_iccp_chunk(true);
        let header = decoder.read_header_info()?;
        let size = [header.width, header.height];
        if size.iter().any(|&n| n > most) {
            return Err(ReliefError::TooLarge(size));
        }
        let is_interlaced = header.interlaced;
        let reader = decoder.read_info()?;
        let channels = reader.output_color_type().0.samples();
        Ok(Self::Png(Box::new(PngReading {
            reader,
            channels,
            rows: rows(size, is_interlaced),
            shrinking: Shrinking::new(size),
        })))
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
        let has_alpha = matches!(
            self.reader.output_color_type().0,
            ColorType::GrayscaleAlpha | ColorType::Rgba
        );
        for _ in 0..ROWS_AT_ONCE {
            let Some([y, first, step]) = self.rows.next() else {
                return Ok(true);
            };
            let Some(row) = self.reader.next_row()? else {
                return Ok(true);
            };
            let xs = (first..self.shrinking.from[0]).step_by(step as usize);
            for (pixel, x) in row.data().chunks_exact(self.channels).zip(xs) {
                let [red, green, blue] = match pixel {
                    [red, green, blue, ..] => [*red, *green, *blue].map(u32::from),
                    _ => [u32::from(pixel[0]); 3],
                };
                // As bright as the eye sees it, on a black ground.
                let grey = (red * 299 + green * 587 + blue * 114 + 500) / 1000;
                let alpha = pixel
                    .last()
                    .filter(|_| has_alpha)
                    .map_or(255, |&a| u32::from(a));
                let value = u8::try_from(grey * alpha / 255).unwrap_or(u8::MAX);
                self.shrinking.add([x, y], value);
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

    use super::*;

    /// A PNG file with these pixels.
    fn file(size: [u32; 2], color: ColorType, pixels: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, size[0], size[1]);
        encoder.set_color(color);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(pixels).unwrap();
        drop(writer);
        bytes
    }

    fn read(bytes: Vec<u8>, most: u32) -> Result<Relief, ReliefError> {
        let mut reading = ReliefReading::png(Box::new(Cursor::new(bytes)), most)?;
        loop {
            if let Some(relief) = reading.step()? {
                return Ok(relief);
            }
        }
    }

    #[test]
    fn images_become_grey_and_small() {
        let relief = read(file([2, 1], ColorType::Grayscale, &[0, 255]), 16).unwrap();
        let bright = |at: [f64; 2]| relief.at(at);
        assert!(bright([-0.6, 0.0]).abs() < 1e-9 && (bright([0.6, 0.9]) - 1.0).abs() < 1e-9);
        assert!((bright([0.0, 0.0]) - 0.5).abs() < 1e-9);
        assert!(bright([1.1, 0.0]).abs() < 1e-9);
        // Green is brighter than blue, and nothing is seen of what is transparent.
        let pixels = [0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 0];
        let relief = read(file([3, 1], ColorType::Rgba, &pixels), 16).unwrap();
        assert_eq!(*relief.values, [150, 29, 0]);
        let white = vec![255; 2000 * 3];
        let relief = read(file([2000, 3], ColorType::Grayscale, &white), 4096).unwrap();
        assert_eq!((relief.size, relief.values[5]), ([512, 3], 255));
    }

    #[test]
    fn what_is_no_image_or_too_large_is_told() {
        let large = file([20, 1], ColorType::Grayscale, &[0; 20]);
        assert!(matches!(
            read(large, 16),
            Err(ReliefError::TooLarge([20, 1]))
        ));
        let mut cut = file([64, 64], ColorType::Grayscale, &[7; 64 * 64]);
        cut.truncate(60);
        assert!(matches!(read(cut, 64), Err(ReliefError::Damaged(_))));
        assert!(matches!(
            read(b"text".into(), 64),
            Err(ReliefError::Damaged(_))
        ));
    }

    #[test]
    fn an_interlaced_image_has_each_pixel_once() {
        for size in [[1, 1], [3, 9], [17, 5]] {
            let mut seen = vec![0; (size[0] * size[1]) as usize];
            for [y, first, step] in rows(size, true) {
                for x in (first..size[0]).step_by(step as usize) {
                    seen[(y * size[0] + x) as usize] += 1;
                }
            }
            assert!(seen.iter().all(|&count| count == 1), "{size:?}");
        }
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
