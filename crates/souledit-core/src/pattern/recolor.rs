//! Patterns that swap a block for the one nearest to a changed form of its colour.

use std::fmt::{self, Debug};
use std::sync::{Arc, OnceLock};

use super::named::as_kind;
use super::{Change, PatternPlan};
use crate::common::state::{
    BlockColors, BlockId, Color, Fact, StateId, StateSet, StateTable, Wanted,
};
use crate::parse::{ParseError, ParseErrorKind, Reader};

/// From how many blocks one is picked at random.
const CHOICES: usize = 3;

/// The smallest change of lightness that counts as one.
const LEAST: f32 = 0.005;
/// How much lighter or darker the wanted colour is.
const STEP: f32 = 0.05;

/// Which way the lightness goes.
#[derive(Clone, Copy, Debug)]
pub enum Towards {
    /// Up.
    Light,
    /// Down.
    Dark,
}

/// Reads `[randomize=true][max-complexity=100]` of a pattern that makes blocks lighter or darker.
pub fn shade(reader: &mut Reader<'_>, towards: Towards) -> Result<PatternPlan, ParseError> {
    let randomize = reader.optional_bracket(Reader::switch)?;
    let max_unevenness = match randomize {
        Some(_) => reader.optional_bracket(|r| r.integer(0..=100))?,
        None => None,
    };
    let max_unevenness = max_unevenness.and_then(|most| u8::try_from(most).ok());
    let count = if randomize == Some(false) { 1 } else { CHOICES };
    let wanted = move |old: Color| {
        let lightness = old.lightness;
        let (sum, range) = match towards {
            Towards::Light => (STEP, (lightness + LEAST, f32::INFINITY)),
            Towards::Dark => (-STEP, (f32::NEG_INFINITY, lightness - LEAST)),
        };
        let color = Color {
            lightness: lightness + sum,
            ..old
        };
        (color, range)
    };
    Ok(recolor(reader, count, max_unevenness, wanted))
}

/// Swaps each block for the one nearest to what `change` makes of its colour.
pub fn tint(
    reader: &Reader<'_>,
    change: impl Fn(Color) -> Color + Send + Sync + 'static,
) -> PatternPlan {
    let anything = (f32::NEG_INFINITY, f32::INFINITY);
    recolor(reader, 1, None, move |old| (change(old), anything))
}

/// Swaps each block for one that looks as it does with so much less light, from 1 for all of it to
/// 0 for none. One that is lighter never comes.
pub fn shadow(reader: &Reader<'_>, light: f32) -> PatternPlan {
    recolor(reader, 1, None, move |old| {
        let color = Color {
            lightness: old.lightness * light,
            red: old.red * light,
            yellow: old.yellow * light,
        };
        (color, (f32::NEG_INFINITY, old.lightness))
    })
}

fn recolor(
    reader: &Reader<'_>,
    count: usize,
    max_unevenness: Option<u8>,
    wanted: impl Fn(Color) -> (Color, (f32, f32)) + Send + Sync + 'static,
) -> PatternPlan {
    let context = reader.context();
    let table = &context.states;
    let recolor = Arc::new(Recolor {
        table: Arc::clone(table),
        colors: Arc::clone(&context.colors),
        max_unevenness: max_unevenness.unwrap_or(100),
        forbidden: context.forbidden.clone(),
        wanted: Box::new(wanted),
        found: OnceLock::new(),
    });
    let choice = |number| {
        let recolor = Arc::clone(&recolor);
        let change = move |old| recolor.change(old, number);
        (
            PatternPlan::other(Change::new(Arc::clone(table), change)),
            1.0,
        )
    };
    PatternPlan::mix((0..count).map(choice).collect())
}

type Rule = dyn Fn(Color) -> (Color, (f32, f32)) + Send + Sync;

type Found = OnceLock<[Option<BlockId>; CHOICES]>;

struct Recolor {
    table: Arc<StateTable>,
    colors: Arc<BlockColors>,
    max_unevenness: u8,
    forbidden: StateSet,
    /// The colour a block should have, and the range of its lightness.
    wanted: Box<Rule>,
    /// What was found for each kind of block, the best first. Empty until the first one is asked.
    found: OnceLock<Box<[Found]>>,
}

impl Recolor {
    /// The choice with this number for an old state, `None` if the block stays.
    fn change(&self, old: StateId, number: usize) -> Option<StateId> {
        let id = self.table.id_of(old)?;
        let all = self.found.get_or_init(|| {
            let blocks = self.table.blocks().iter();
            blocks.map(|_| OnceLock::new()).collect()
        });
        let found = all.get(id.get())?.get_or_init(|| self.find(old));
        let new = found[number].or(found[0]).filter(|&new| new != id)?;
        as_kind(&self.table, old, new)
    }

    #[cold]
    fn find(&self, old: StateId) -> [Option<BlockId>; CHOICES] {
        const NOTHING: [Option<BlockId>; CHOICES] = [None; CHOICES];
        let (table, colors) = (&self.table, &self.colors);
        // What holds data is not swapped for its looks.
        let has_data = table.with_fact(Fact::BlockEntity).contains(old);
        let Some(own) = colors.of(table, old).filter(|_| !has_data) else {
            return NOTHING;
        };
        let (color, lightness) = (self.wanted)(own);
        let wanted = Wanted {
            color,
            lightness,
            max_unevenness: self.max_unevenness,
            forbidden: &self.forbidden,
        };
        let found = colors.nearest(table, &wanted);
        // Many blocks have the same colour: one that is as near as the best stays.
        let found_color = |id| colors.of(table, table.block(id).default_state());
        let best = found[0].and_then(found_color);
        let may_stay = (lightness.0..=lightness.1).contains(&own.lightness);
        let is_best = best.is_none_or(|best| own.distance(color) <= best.distance(color));
        if may_stay && is_best { NOTHING } else { found }
    }
}

impl Debug for Recolor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Recolor").finish_non_exhaustive()
    }
}

/// Reads how strongly a colour counts, `[128]` of 255, as a share of 1. Without it all of it.
pub fn strength(reader: &mut Reader<'_>) -> Result<f32, ParseError> {
    let given = reader.optional_bracket(|r| r.integer(0..=i32::from(u8::MAX)))?;
    let given = given.and_then(|given| u8::try_from(given).ok());
    Ok(f32::from(given.unwrap_or(u8::MAX)) / f32::from(u8::MAX))
}

/// Reads a colour: `[255][128][0]` or `[#ff8000]`, there also without `#`.
pub fn color(reader: &mut Reader<'_>) -> Result<Color, ParseError> {
    const LARGEST: i32 = 255;
    let start = reader.at();
    let code = reader.bracket(|reader| {
        let sign = reader.eat("#");
        let word = reader.word(|c| c.is_ascii_alphanumeric());
        let code = Some(word.text).filter(|text| text.len() == 6);
        let code = code.and_then(|text| u32::from_str_radix(text, 16).ok());
        if code.is_none() && (sign || word.text.parse::<u32>().is_err()) {
            return Err(word.error(ParseErrorKind::NoColor));
        }
        Ok(code)
    })?;
    if let Some(code) = code {
        return Ok(Color::rgb(code));
    }
    reader.back_to(start);
    let mut code = 0;
    for _ in 0..3 {
        let part = reader.bracket(|r| r.integer(0..=LARGEST))?;
        code = code << 8 | part.unsigned_abs();
    }
    Ok(Color::rgb(code))
}
