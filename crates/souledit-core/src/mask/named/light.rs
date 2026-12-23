//! `#light`: blocks with a light level in a range. Also the mask of all others that ask for light.

use std::ops::RangeInclusive;

use crate::common::light::{SectionLight, level};
use crate::common::pos::SectionPos;
use crate::common::section::BlockSet;
use crate::mask::{Mask, MaskPlan};
use crate::op::Reach;
use crate::parse::{Named, ParseError, Reader};
use crate::world::OldWorld;

pub const NAMED: Named<MaskPlan> = Named {
    names: &["#light"],
    usage: "[min][max]",
    example: "#light[0][7]",
    text: "pattern-mask.mask.light",
    parse: |reader| Ok(lit(From::Any, levels(reader)?)),
};

/// What the light comes from.
#[derive(Clone, Copy, Debug)]
pub(super) enum From {
    Sky,
    Blocks,
    /// The brighter of the two.
    Any,
}

/// Reads the lowest and the highest level.
pub(super) fn levels(reader: &mut Reader<'_>) -> Result<RangeInclusive<u8>, ParseError> {
    let mut level = || {
        let level = reader.bracket(|r| r.integer(0..=15))?;
        Ok(u8::try_from(level).unwrap_or(0))
    };
    Ok(level()?..=level()?)
}

/// The blocks with these levels. What lies in no world is dark.
pub(super) fn lit(from: From, levels: RangeInclusive<u8>) -> MaskPlan {
    MaskPlan::other(Lit { from, levels })
}

#[derive(Debug)]
struct Lit {
    from: From,
    levels: RangeInclusive<u8>,
}

impl Mask for Lit {
    fn reach(&self) -> Reach {
        Reach {
            light: true,
            ..Reach::NONE
        }
    }

    fn retain(&self, at: SectionPos, old: &dyn OldWorld, set: &mut BlockSet) {
        let SectionLight { sky, block } = old.light(at).unwrap_or(&SectionLight::DARK);
        let asked = set.clone();
        for place in asked.iter() {
            let level = match self.from {
                From::Sky => level(sky, place),
                From::Blocks => level(block, place),
                From::Any => level(sky, place).max(level(block, place)),
            };
            if !self.levels.contains(&level) {
                set.remove(place);
            }
        }
    }
}
