//! Whole rows of blocks along x, and counting over many of them.

use crate::common::pos::{BlockIndex, SectionPos};
use crate::common::section::BlockSet;

/// The blocks from `low` to `high` of a row, both counted from the first block of the section.
/// What lies outside the section is cut off.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped to 0..=16, and the difference has at most 16 bits"
)]
pub(super) fn span(low: i64, high: i64) -> u16 {
    let low = low.clamp(0, 16);
    let end = high.saturating_add(1).clamp(low, 16);
    ((1_u32 << end) - (1_u32 << low)) as u16
}

/// The coordinates of a section's first block.
pub(super) fn first_block(section: SectionPos) -> [i64; 3] {
    let first = section.bounds().min();
    [first.x, first.y, first.z].map(i64::from)
}

/// The set with the same rows (one per z) in every layer from `low` to `high`, in world heights.
pub(super) fn layers(section: SectionPos, rows: &[u16; 16], low: i32, high: i32) -> BlockSet {
    let mut layer = BlockSet::EMPTY;
    for (z, &row) in (0..).zip(rows) {
        layer.set_row(BlockIndex::at(0, 0, z), row);
    }
    let first = i64::from(section.bounds().min().y);
    let heights = span(i64::from(low) - first, i64::from(high) - first);
    let mut words = [0; 64];
    for (y, to) in words.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        if heights >> y & 1 == 1 {
            to.copy_from_slice(&layer.words()[..4]);
        }
    }
    BlockSet::from_words(words)
}

/// The numbers from `low` to `high`, each with the weight 1. If there are more than `steps`,
/// neighbours are joined: one in their middle stands for all, its weight is their number.
pub(super) fn sampled(low: i64, high: i64, steps: i64) -> impl Iterator<Item = (i64, u64)> + Clone {
    let count = (high - low + 1).max(0);
    // An odd number has a middle.
    let group = (count / steps + i64::from(count % steps != 0)) | 1;
    let starts = (0..).map(move |n| low + n * group);
    starts
        .take_while(move |&start| start <= high)
        .map(move |start| {
            let joined = group.min(high - start + 1);
            (start + joined / 2, joined.unsigned_abs())
        })
}
