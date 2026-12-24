//! Images in colour, read from PNG files row by row.

use std::fmt;
use std::io::{BufReader, Read, Seek};
use std::sync::Arc;

use png::{ColorType, Decoder, DecodingError, Limits, Reader, Transformations};

use crate::common::harmless;
use crate::engine::{Memory, Permit};

/// The rows of an image that are read in one step.
pub(crate) const ROWS_AT_ONCE: usize = 64;
/// The bytes that reading an image may take.
const MOST_BYTES: usize = 64 << 20;
/// A pixel covers less than this: the block under it stays.
const LEAST_ALPHA: u8 = 128;

/// Red, green, blue, and how much it covers.
pub type Pixel = [u8; 4];

/// Why an image could not be read.
#[derive(Debug)]
pub enum PictureError {
    /// It is no image of this kind or is damaged, or the file cannot be read; the reason.
    Damaged(String),
    /// It has more pixels along a side than allowed.
    TooLarge([u32; 2]),
    /// Others are read that take the memory. Later there is room for it.
    MemoryFull,
}

impl From<DecodingError> for PictureError {
    fn from(error: DecodingError) -> Self {
        Self::Damaged(harmless(&error.to_string()))
    }
}

/// A file that holds an image.
pub trait ImageFile: Read + Seek + Send {}

impl<F: Read + Seek + Send> ImageFile for F {}

/// A PNG file whose pixels come row by row, in the order in which they stand in it.
pub struct PixelRows {
    reader: Reader<BufReader<Box<dyn ImageFile>>>,
    channels: usize,
    has_alpha: bool,
    size: [u32; 2],
    is_interlaced: bool,
    /// Where the pixels of each row lie: the row, the first column and the step to the next one.
    rows: Box<dyn Iterator<Item = [u32; 3]> + Send>,
}

impl PixelRows {
    /// Reads the head of a file with at most so many pixels along each side.
    pub fn open(file: Box<dyn ImageFile>, most: u32) -> Result<Self, PictureError> {
        let limits = Limits { bytes: MOST_BYTES };
        let mut decoder = Decoder::new_with_limits(BufReader::new(file), limits);
        decoder.set_transformations(Transformations::normalize_to_color8());
        decoder.set_ignore_text_chunk(true);
        decoder.set_ignore_iccp_chunk(true);
        let header = decoder.read_header_info()?;
        let size = [header.width, header.height];
        if size.iter().any(|&n| n > most) {
            return Err(PictureError::TooLarge(size));
        }
        let is_interlaced = header.interlaced;
        let reader = decoder.read_info()?;
        let color = reader.output_color_type().0;
        Ok(Self {
            reader,
            channels: color.samples(),
            has_alpha: matches!(color, ColorType::GrayscaleAlpha | ColorType::Rgba),
            size,
            is_interlaced,
            rows: rows(size, is_interlaced),
        })
    }

    /// The pixels along each side.
    pub const fn size(&self) -> [u32; 2] {
        self.size
    }

    /// Calls `each` with the place and the content of the pixels of the next row. `false` once
    /// there is none left.
    pub(crate) fn read_row(
        &mut self,
        mut each: impl FnMut([u32; 2], Pixel),
    ) -> Result<bool, PictureError> {
        let Some([y, first, step]) = self.rows.next() else {
            return Ok(false);
        };
        let Some(row) = self.reader.next_row()? else {
            return Ok(false);
        };
        let xs = (first..self.size[0]).step_by(step as usize);
        for (pixel, x) in row.data().chunks_exact(self.channels).zip(xs) {
            let [red, green, blue] = match *pixel {
                [red, green, blue, ..] => [red, green, blue],
                _ => [pixel[0]; 3],
            };
            let alpha = pixel.last().filter(|_| self.has_alpha);
            each([x, y], [red, green, blue, alpha.map_or(u8::MAX, |&a| a)]);
        }
        Ok(true)
    }
}

impl fmt::Debug for PixelRows {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("PixelRows").field(&self.size).finish()
    }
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

/// An image in colour, 4 bytes for each pixel.
#[derive(Clone, PartialEq, Eq)]
pub struct Picture {
    size: [u32; 2],
    /// Row by row.
    pixels: Box<[Pixel]>,
}

impl Picture {
    /// The memory for one of this size.
    const fn bytes(size: [u32; 2]) -> usize {
        size[0] as usize * size[1] as usize * size_of::<Pixel>()
    }

    fn empty(size: [u32; 2]) -> Self {
        let count = size[0] as usize * size[1] as usize;
        Self {
            size,
            pixels: vec![[0; 4]; count].into_boxed_slice(),
        }
    }

    /// The pixels along each side.
    pub const fn size(&self) -> [u32; 2] {
        self.size
    }

    /// The colour of a pixel as `0xrrggbb`, `None` where the image is see-through or over.
    pub fn color(&self, at: [u32; 2]) -> Option<u32> {
        let [red, green, blue, alpha] = self.pixel(at);
        (alpha >= LEAST_ALPHA).then(|| u32::from_be_bytes([0, red, green, blue]))
    }

    fn place(&self, [x, y]: [u32; 2]) -> usize {
        y as usize * self.size[0] as usize + x as usize
    }

    fn pixel(&self, at: [u32; 2]) -> Pixel {
        self.pixels.get(self.place(at)).copied().unwrap_or_default()
    }

    fn put(&mut self, at: [u32; 2], pixel: Pixel) {
        let place = self.place(at);
        if let Some(old) = self.pixels.get_mut(place) {
            *old = pixel;
        }
    }
}

impl fmt::Debug for Picture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Picture").field(&self.size).finish()
    }
}

/// An image on its way into the memory.
#[derive(Debug)]
pub struct PictureReading {
    rows: PixelRows,
    /// An interlaced image that becomes smaller: its rows come in no order, so it is read as a
    /// whole first. With it the next of its rows to go on with.
    whole: Option<(Picture, u32)>,
    shrinking: Shrinking,
    /// For the pixels of all of it.
    _memory: Permit,
}

impl PictureReading {
    /// Reads an image that is needed with so many pixels along each side. Along a side that has
    /// fewer it stays as it is. All that are read share the memory; one that needs more than all of
    /// it has to be the only one.
    pub fn new(
        rows: PixelRows,
        wanted: [u32; 2],
        memory: &Arc<Memory>,
    ) -> Result<Self, PictureError> {
        let from = rows.size;
        let to = [0, 1].map(|axis| wanted[axis].clamp(1, from[axis].max(1)));
        let is_first_read = rows.is_interlaced && to != from;
        let bytes = Picture::bytes(to)
            + if is_first_read {
                Picture::bytes(from)
            } else {
                0
            };
        if memory.used() > 0 && !memory.has(bytes) {
            return Err(PictureError::MemoryFull);
        }
        Ok(Self {
            rows,
            _memory: memory.take(bytes),
            whole: is_first_read.then(|| (Picture::empty(from), 0)),
            shrinking: Shrinking::new(from, to),
        })
    }

    /// Goes on for a millisecond or two. Answers the image once it is there. After that, and after
    /// an error, there is nothing more to do.
    pub fn step(&mut self) -> Result<Option<Picture>, PictureError> {
        for _ in 0..ROWS_AT_ONCE {
            if !self.read_row()? {
                return Ok(Some(self.shrinking.finish()));
            }
        }
        Ok(None)
    }

    fn read_row(&mut self) -> Result<bool, PictureError> {
        let Self {
            rows,
            whole,
            shrinking,
            ..
        } = self;
        let Some((whole, next)) = whole else {
            return rows.read_row(|at, pixel| shrinking.add(at, pixel));
        };
        if rows.read_row(|at, pixel| whole.put(at, pixel))? {
            return Ok(true);
        }
        let y = *next;
        *next += 1;
        for x in 0..rows.size[0] {
            shrinking.add([x, y], whole.pixel([x, y]));
        }
        Ok(*next < rows.size[1])
    }
}

/// Makes one pixel of all that fall on it. The rows come from the first to the last, unless the
/// size stays.
#[derive(Debug)]
struct Shrinking {
    from: [u32; 2],
    picture: Picture,
    /// The row of the result that is added up.
    row: u32,
    sums: Vec<Sum>,
}

/// Pixels added up, each counting as much as it covers.
#[derive(Clone, Copy, Debug, Default)]
struct Sum {
    colors: [u64; 3],
    alpha: u64,
    count: u64,
}

impl Sum {
    fn add(&mut self, [red, green, blue, alpha]: Pixel) {
        for (sum, part) in self.colors.iter_mut().zip([red, green, blue]) {
            *sum += u64::from(part) * u64::from(alpha);
        }
        self.alpha += u64::from(alpha);
        self.count += 1;
    }

    fn mean(self) -> Pixel {
        let mean = |sum: u64, count: u64| {
            let count = count.max(1);
            u8::try_from((sum + count / 2) / count).unwrap_or(u8::MAX)
        };
        let [red, green, blue] = self.colors.map(|sum| mean(sum, self.alpha));
        [red, green, blue, mean(self.alpha, self.count)]
    }
}

impl Shrinking {
    fn new(from: [u32; 2], to: [u32; 2]) -> Self {
        Self {
            from,
            picture: Picture::empty(to),
            row: 0,
            sums: vec![Sum::default(); to[0] as usize],
        }
    }

    fn add(&mut self, [x, y]: [u32; 2], pixel: Pixel) {
        if self.from == self.picture.size {
            return self.picture.put([x, y], pixel);
        }
        let row = scaled(y, self.from[1], self.picture.size[1]);
        if row != self.row {
            self.finish_row();
            self.row = row;
        }
        let column = scaled(x, self.from[0], self.picture.size[0]);
        if let Some(sum) = self.sums.get_mut(column as usize) {
            sum.add(pixel);
        }
    }

    fn finish_row(&mut self) {
        for (x, sum) in (0..).zip(&mut self.sums) {
            self.picture.put([x, self.row], std::mem::take(sum).mean());
        }
    }

    fn finish(&mut self) -> Picture {
        if self.from != self.picture.size {
            self.finish_row();
        }
        std::mem::replace(&mut self.picture, Picture::empty([0, 0]))
    }
}

/// Where a place among `from` lies among `to`.
pub(crate) fn scaled(at: u32, from: u32, to: u32) -> u32 {
    let place = u64::from(at) * u64::from(to) / u64::from(from.max(1));
    u32::try_from(place).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use crate::sim::{png, png_of};

    use super::*;

    const RED: Pixel = [255, 0, 0, 255];
    const BLUE: Pixel = [0, 0, 255, 255];
    const NOTHING: Pixel = [0, 255, 0, 0];

    fn read(bytes: Vec<u8>, wanted: [u32; 2]) -> Result<Picture, PictureError> {
        let rows = PixelRows::open(Box::new(Cursor::new(bytes)), 64)?;
        let mut reading = PictureReading::new(rows, wanted, &Arc::new(Memory::new(0)))?;
        loop {
            if let Some(picture) = reading.step()? {
                return Ok(picture);
            }
        }
    }

    #[test]
    fn colours_come_out_as_they_are_in_the_file() {
        let picture = read(png([2, 2], &[RED, BLUE, NOTHING, RED]), [2, 2]).unwrap();
        assert_eq!(picture.color([0, 0]), Some(0xff_0000));
        assert_eq!(picture.color([1, 0]), Some(0x00_00ff));
        assert_eq!(picture.color([0, 1]), None);
        assert_eq!(picture.color([5, 5]), None);
        let grey = png_of([1, 1], ColorType::Grayscale, &[0x40]);
        let picture = read(grey, [1, 1]).unwrap();
        assert_eq!(picture.color([0, 0]), Some(0x40_4040));
    }

    #[test]
    fn a_smaller_image_has_the_mean_of_what_covers() {
        let wide = png([4, 1], &[RED, BLUE, NOTHING, RED]);
        let picture = read(wide.clone(), [2, 9]).unwrap();
        assert_eq!(picture.size(), [2, 1]);
        assert_eq!(picture.color([0, 0]), Some(0x80_0080));
        // What is see-through adds no colour.
        assert_eq!(picture.color([1, 0]), Some(0xff_0000));
        let picture = read(wide, [1, 1]).unwrap();
        assert_eq!(picture.color([0, 0]), Some(0xaa_0055));
        let picture = read(png([2, 1], &[NOTHING, NOTHING]), [1, 1]).unwrap();
        assert_eq!(picture.color([0, 0]), None);
        let picture = read(png([1, 4], &[RED, RED, BLUE, BLUE]), [1, 2]).unwrap();
        assert_eq!(picture.color([0, 0]), Some(0xff_0000));
        assert_eq!(picture.color([0, 1]), Some(0x00_00ff));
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
    fn images_that_are_read_share_the_memory() {
        let memory = Arc::new(Memory::new(6 * 6 * size_of::<Pixel>()));
        let begin = |wanted| {
            let bytes = png([4, 4], &[RED; 16]);
            let mut rows = PixelRows::open(Box::new(Cursor::new(bytes)), 64).unwrap();
            // Read as a whole before it is made smaller.
            rows.is_interlaced = true;
            PictureReading::new(rows, wanted, &memory)
        };
        let first = begin([2, 2]).unwrap();
        assert_eq!(memory.used(), (16 + 4) * size_of::<Pixel>());
        assert!(matches!(begin([2, 2]), Err(PictureError::MemoryFull)));
        assert!(begin([4, 4]).is_ok());
        drop(first);
        assert_eq!(memory.used(), 0);
        assert!(begin([2, 2]).is_ok());
    }

    #[test]
    fn what_is_no_image_or_too_large_is_told() {
        let large = png([65, 1], &[RED; 65]);
        assert!(matches!(
            read(large, [1, 1]),
            Err(PictureError::TooLarge([65, 1]))
        ));
        let mut cut = png([64, 64], &[BLUE; 64 * 64]);
        cut.truncate(60);
        for bytes in [cut, b"text".to_vec(), Vec::new()] {
            assert!(matches!(
                read(bytes, [64, 64]),
                Err(PictureError::Damaged(_))
            ));
        }
    }
}
