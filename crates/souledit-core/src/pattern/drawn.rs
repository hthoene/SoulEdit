//! Blocks drawn as letters: layers of rows, and a legend.

use std::sync::Arc;

use super::Pattern;
use crate::common::pos::{BlockBox, BlockPos, SectionPos};
use crate::common::section::{BlockSet, SectionContent};
use crate::common::shape::Shape;
use crate::op::Reach;
use crate::world::OldWorld;

/// What stands for a block that stays as it is.
const BLANK: char = ' ';

/// Where which letter of a legend stands. As a shape it is the places with a letter.
#[derive(Debug)]
pub struct Drawing {
    /// All repetitions.
    area: BlockBox,
    /// The letter of each place of the stack, x first, then z, then y; from 1 on, 0 for none.
    cells: Vec<u8>,
    /// The size of the stack.
    size: [usize; 3],
}

/// Why letters are no drawing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoDrawing {
    /// There is no row with a letter, or it reaches beyond all worlds.
    Empty,
    /// This letter, in this layer and row counted from 0, is not in the legend.
    Unknown(char, usize, usize),
    /// The legend has more letters than there can be.
    Letters,
    /// It has more places than there can be, blanks included.
    Large,
}

impl Drawing {
    /// The most letters of a legend.
    pub const MOST_LETTERS: usize = 200;
    /// The most places of the stack, blanks included.
    pub const MOST_PLACES: usize = 4 << 20;

    /// Layers from below to above, each with rows from north to south and letters from west to east,
    /// `corner` being the lowest block in the north-west. The whole stack is put on top of itself so
    /// many `times`. A blank leaves a block as it is, and so does a row or layer that ends early.
    pub fn new(
        corner: BlockPos,
        layers: &[Vec<String>],
        legend: &[char],
        times: u32,
    ) -> Result<Self, NoDrawing> {
        if legend.len() > Self::MOST_LETTERS {
            return Err(NoDrawing::Letters);
        }
        let rows = || layers.iter().flatten();
        let width = rows().map(|row| row.chars().count()).max().unwrap_or(0);
        let depth = layers.iter().map(Vec::len).max().unwrap_or(0);
        let size = [width, depth, layers.len()];
        let places = width.saturating_mul(depth).saturating_mul(layers.len());
        if places > Self::MOST_PLACES {
            return Err(NoDrawing::Large);
        }
        let mut cells = vec![0; places];
        for (y, layer) in layers.iter().enumerate() {
            for (z, row) in layer.iter().enumerate() {
                for (x, letter) in row.chars().enumerate().filter(|&(_, one)| one != BLANK) {
                    let known = legend.iter().position(|&one| one == letter);
                    let known = known.and_then(|known| u8::try_from(known + 1).ok());
                    let known = known.ok_or(NoDrawing::Unknown(letter, y, z))?;
                    cells[(y * depth + z) * width + x] = known;
                }
            }
        }
        if cells.iter().all(|&cell| cell == 0) || times == 0 {
            return Err(NoDrawing::Empty);
        }
        let last = |from: i32, count: usize| {
            let end = i64::from(from) + i64::try_from(count).ok()? - 1;
            i32::try_from(end).ok()
        };
        let height = layers.len().saturating_mul(times as usize);
        let end = (last(corner.x, width).zip(last(corner.y, height))).zip(last(corner.z, depth));
        let ((x, y), z) = end.ok_or(NoDrawing::Empty)?;
        Ok(Self {
            area: BlockBox::new(corner, BlockPos::new(x, y, z)),
            cells,
            size,
        })
    }

    /// The letter at a block, from 1 on.
    fn letter(&self, at: BlockPos) -> u8 {
        if !self.area.contains(at) {
            return 0;
        }
        let min = self.area.min();
        let [width, depth, height] = self.size;
        let from = |at: i32, min: i32| at.abs_diff(min) as usize;
        let (x, y, z) = (from(at.x, min.x), from(at.y, min.y), from(at.z, min.z));
        let cell = ((y % height) * depth + z) * width + x;
        self.cells.get(cell).copied().unwrap_or(0)
    }
}

impl Shape for Drawing {
    fn bounds(&self) -> BlockBox {
        self.area
    }

    fn blocks_in(&self, section: SectionPos) -> BlockSet {
        let near = BlockSet::from_box(section, &self.area);
        let is_drawn = |&block: &_| self.letter(section.block(block)) != 0;
        near.iter().filter(is_drawn).collect()
    }
}

/// Puts a pattern of its own at each letter of a drawing.
#[derive(Debug)]
pub struct Drawn {
    /// Where the letters are.
    pub drawing: Arc<Drawing>,
    /// What they stand for, in the order of the legend.
    pub legend: Vec<Box<dyn Pattern>>,
}

impl Pattern for Drawn {
    fn reach(&self) -> Reach {
        let reaches = self.legend.iter().map(|pattern| pattern.reach());
        reaches.fold(Reach::NONE, Reach::and)
    }

    fn fill(&self, at: SectionPos, old: &dyn OldWorld, set: &BlockSet, new: &mut SectionContent) {
        let mut letters = vec![BlockSet::EMPTY; self.legend.len()];
        for block in set.iter() {
            let letter = usize::from(self.drawing.letter(at.block(block)));
            if let Some(set) = letter.checked_sub(1).and_then(|one| letters.get_mut(one)) {
                set.insert(block);
            }
        }
        for (pattern, set) in self.legend.iter().zip(&letters) {
            if !set.is_empty() {
                pattern.fill(at, old, set, new);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layers(all: &[&[&str]]) -> Vec<Vec<String>> {
        let rows = |rows: &&[&str]| rows.iter().map(|&row| row.to_owned()).collect();
        all.iter().map(rows).collect()
    }

    #[test]
    fn letters_lie_from_west_to_east_from_north_to_south_and_from_below_to_above() {
        let corner = BlockPos::new(-2, 15, 14);
        let stack = layers(&[&["SSS", "D"], &["", " S"]]);
        let drawing = Drawing::new(corner, &stack, &['S', 'D'], 2).unwrap();
        assert_eq!(
            drawing.bounds(),
            BlockBox::new(corner, BlockPos::new(0, 18, 15))
        );
        let at = |x, y, z| drawing.letter(corner.offset([x, y, z]));
        assert_eq!(
            [at(0, 0, 0), at(2, 0, 0), at(0, 0, 1), at(1, 0, 1)],
            [1, 1, 2, 0]
        );
        assert_eq!(
            [at(1, 1, 1), at(1, 1, 0), at(0, 2, 1), at(1, 3, 1)],
            [1, 0, 2, 1]
        );
        assert_eq!([at(3, 0, 0), at(0, 4, 0), at(-1, 0, 0)], [0; 3]);
        let sections = [-1, 0].into_iter().flat_map(|x| [0, 1].map(|y| (x, y)));
        let blocks = sections.map(|(x, y)| drawing.blocks_in(SectionPos::new(x, y, 0)).count());
        assert_eq!(blocks.sum::<u32>(), 10);

        let wrong =
            |stack: &[&[&str]]| Drawing::new(corner, &layers(stack), &['S'], 1).unwrap_err();
        assert_eq!(
            wrong(&[&["S"], &["S", "Sx"]]),
            NoDrawing::Unknown('x', 1, 1)
        );
        assert_eq!(wrong(&[&["  "]]), NoDrawing::Empty);
        assert_eq!(wrong(&[]), NoDrawing::Empty);
        // A long row and many short ones.
        let long = "S".repeat(3_000);
        let mut rows = vec![""; 3_000];
        rows.push(&long);
        assert_eq!(wrong(&[&rows]), NoDrawing::Large);
    }
}
