//! What can be wrong in the text of a pattern or mask.

use crate::common::shared::{Fault, Text};
use std::fmt;
use std::ops::Range;

use super::{Held, MAX_DISTANCE};
use crate::common::nbt::SnbtErrorKind;
use crate::expr::ExprErrorKind;

/// Why a text is no pattern or mask, and where.
#[derive(Clone, Debug, PartialEq)]
pub struct ParseError {
    /// The faulty bytes of the text; empty where something is missing.
    pub at: Range<usize>,
    /// What is wrong there.
    pub kind: ParseErrorKind,
}

/// What is wrong in a text. Names are in small letters.
#[derive(Clone, Debug, PartialEq)]
pub enum ParseErrorKind {
    /// This character has to come here.
    Expected(char),
    /// Nothing can begin with this character here.
    Unexpected(char),
    /// A pattern has to come here.
    NoPattern,
    /// A mask has to come here.
    NoMask,
    /// A transform has to come here.
    NoTransform,
    /// A name has to come here.
    NoName,
    /// A number has to come here.
    NoNumber,
    /// The number has decimals, but only whole ones make sense here.
    NoWholeNumber,
    /// The number is too small or too large.
    OutOfRange {
        /// The smallest number possible.
        min: f64,
        /// The largest number possible.
        max: f64,
    },
    /// The server has no such block.
    UnknownBlock(String),
    /// Blocks had numbers before Minecraft 1.13.
    BlockNumber(String),
    /// The server has no such block tag.
    UnknownTag(String),
    /// The tag has no blocks.
    EmptyTag(String),
    /// The server has no such biome.
    UnknownBiome(String),
    /// The server has no such tag of biomes.
    UnknownBiomeTag(String),
    /// The server has no such kind of entity.
    UnknownEntity(String),
    /// There is no pattern of this name.
    UnknownPattern(String),
    /// There is no mask of this name.
    UnknownMask(String),
    /// There is no transform of this name.
    UnknownTransform(String),
    /// The block, or every block if none is named, has no such property.
    UnknownProperty {
        /// The block.
        block: Option<String>,
        /// The name in question.
        property: String,
        /// The names there are.
        known: Vec<String>,
    },
    /// The property cannot have this value.
    UnknownValue {
        /// The property.
        property: String,
        /// The value in question.
        value: String,
        /// The values there are.
        known: Vec<String>,
    },
    /// The property already has a value.
    RepeatedProperty(String),
    /// A share alone: `5%dirt`. What is meant is mostly the mask `%5`.
    SingleShare(f64),
    /// A share alone, with no second transform.
    LonelyTransform,
    /// The shares repeat more blocks in turn than this.
    LongCycle(u32),
    /// It would look for blocks further away than [`MAX_DISTANCE`].
    TooFar,
    /// Too many brackets or prefixes inside each other.
    TooDeep,
    /// Too many parts that look around inside each other.
    TooComplex,
    /// The configuration forbids placing the block.
    Forbidden(String),
    /// The player may not give block entity data.
    DataNotAllowed,
    /// The block has no block entity to put data into.
    NoBlockEntity(String),
    /// The data does not begin like a compound or is too large.
    DataTooLarge,
    /// The data is no SNBT.
    Snbt(SnbtErrorKind),
    /// The expression has a mistake.
    Expression(ExprErrorKind),
    /// Only signs, player heads and spawners take text behind `|`.
    NoText(String),
    /// More lines than the block takes.
    TooManyLines(usize),
    /// There is no block at the named place.
    NothingHeld(Held),
    /// Only players hold items.
    NoHands,
    /// The block at the first position cannot be read from where the sender is.
    FirstPositionAway,
    /// There is no clipboard.
    NoClipboard,
    /// Whole builds cannot stand inside a pattern that is asked for other places.
    NoBuildsInside,
    /// Nobody places whole builds here, as in the edit of another plugin.
    NoBuildsHere,
    /// There is no selection.
    NoSelection,
    /// The server does not tell how much light blocks take.
    NoOpacity,
    /// Nobody says where the sender builds, so there is no place to count from.
    NoPlacement,
    /// `true` or `false` has to come here.
    NoSwitch,
    /// Three numbers or `#rrggbb` have to come here.
    NoColor,
    /// The server has no block that a colour could be compared with.
    NoColoredBlock,
    /// Another plugin does not take its pattern or mask.
    Foreign(Fault),
    /// Only makes sense with a tool or brush, which clicks a block.
    NoClickedBlock,
}

impl ParseErrorKind {
    /// What a player is told.
    pub fn text(&self) -> Text {
        let (key, args) = match self {
            Self::Expected(c) => ("pattern-mask.error.expected", vec![c.to_string()]),
            Self::Unexpected(c) => ("pattern-mask.error.unexpected", vec![c.to_string()]),
            Self::NoPattern => ("pattern-mask.error.no-pattern", vec![]),
            Self::NoMask => ("pattern-mask.error.no-mask", vec![]),
            Self::NoTransform => ("transform.error.none", vec![]),
            Self::NoName => ("pattern-mask.error.no-name", vec![]),
            Self::NoNumber => ("pattern-mask.error.no-number", vec![]),
            Self::NoWholeNumber => ("pattern-mask.error.no-whole-number", vec![]),
            Self::OutOfRange { min, max } => (
                "pattern-mask.error.out-of-range",
                vec![min.to_string(), max.to_string()],
            ),
            Self::UnknownBlock(name) => ("pattern-mask.error.unknown-block", vec![name.clone()]),
            Self::BlockNumber(name) => ("pattern-mask.error.block-number", vec![name.clone()]),
            Self::UnknownTag(name) => ("pattern-mask.error.unknown-tag", vec![name.clone()]),
            Self::EmptyTag(name) => ("pattern-mask.error.empty-tag", vec![name.clone()]),
            Self::UnknownBiome(name) => ("pattern-mask.error.unknown-biome", vec![name.clone()]),
            Self::UnknownBiomeTag(name) => {
                ("pattern-mask.error.unknown-biome-tag", vec![name.clone()])
            }
            Self::UnknownEntity(name) => ("pattern-mask.error.unknown-entity", vec![name.clone()]),
            Self::UnknownPattern(name) => {
                ("pattern-mask.error.unknown-pattern", vec![name.clone()])
            }
            Self::UnknownMask(name) => ("pattern-mask.error.unknown-mask", vec![name.clone()]),
            Self::UnknownTransform(name) => ("transform.error.unknown", vec![name.clone()]),
            Self::UnknownProperty {
                block: Some(block),
                property,
                known,
            } => (
                "pattern-mask.error.unknown-property",
                vec![block.clone(), property.clone(), known.join(", ")],
            ),
            Self::UnknownProperty { property, .. } => (
                "pattern-mask.error.property-of-no-block",
                vec![property.clone()],
            ),
            Self::UnknownValue {
                property,
                value,
                known,
            } => (
                "pattern-mask.error.unknown-value",
                vec![property.clone(), value.clone(), known.join(", ")],
            ),
            Self::RepeatedProperty(name) => {
                ("pattern-mask.error.repeated-property", vec![name.clone()])
            }
            Self::SingleShare(share) => {
                ("pattern-mask.error.single-share", vec![share.to_string()])
            }
            Self::LonelyTransform => ("transform.error.single-share", vec![]),
            Self::LongCycle(limit) => ("pattern-mask.error.long-cycle", vec![limit.to_string()]),
            Self::TooFar => ("pattern-mask.error.too-far", vec![MAX_DISTANCE.to_string()]),
            Self::TooDeep => ("pattern-mask.error.too-deep", vec![]),
            Self::TooComplex => ("pattern-mask.error.too-complex", vec![]),
            Self::Forbidden(name) => ("pattern-mask.error.forbidden", vec![name.clone()]),
            Self::DataNotAllowed => ("pattern-mask.error.data-not-allowed", vec![]),
            Self::NoBlockEntity(name) => ("pattern-mask.error.no-block-entity", vec![name.clone()]),
            Self::DataTooLarge => ("pattern-mask.error.data-too-large", vec![]),
            Self::Snbt(kind) => snbt_text(*kind),
            Self::Expression(kind) => return kind.text(),
            Self::NoText(name) => ("pattern-mask.error.no-text", vec![name.clone()]),
            Self::TooManyLines(lines) => {
                ("pattern-mask.error.too-many-lines", vec![lines.to_string()])
            }
            Self::NothingHeld(Held::Hand) => ("pattern-mask.error.empty-hand", vec![]),
            Self::NothingHeld(Held::OffHand) => ("pattern-mask.error.empty-off-hand", vec![]),
            Self::NothingHeld(Held::Slot(slot)) => {
                ("pattern-mask.error.empty-slot", vec![slot.to_string()])
            }
            Self::NothingHeld(Held::FirstPosition) => {
                ("pattern-mask.error.no-first-position", vec![])
            }
            Self::NoHands => ("pattern-mask.error.no-hands", vec![]),
            Self::FirstPositionAway => ("pattern-mask.error.first-position-away", vec![]),
            Self::NoClipboard => ("pattern-mask.error.no-clipboard", vec![]),
            Self::NoBuildsInside => ("pattern-mask.error.no-builds-inside", vec![]),
            Self::NoBuildsHere => ("pattern-mask.error.no-builds-here", vec![]),
            Self::NoSelection => ("pattern-mask.error.no-selection", vec![]),
            Self::NoOpacity => ("pattern-mask.error.no-opacity", vec![]),
            Self::NoPlacement => ("pattern-mask.error.no-placement", vec![]),
            Self::NoSwitch => ("pattern-mask.error.no-switch", vec![]),
            Self::NoColor => ("pattern-mask.error.no-color", vec![]),
            Self::NoColoredBlock => ("pattern-mask.error.no-colored-block", vec![]),
            Self::Foreign(fault) => return fault.text(),
            Self::NoClickedBlock => ("pattern-mask.error.no-clicked-block", vec![]),
        };
        Text { key, args }
    }
}

fn snbt_text(kind: SnbtErrorKind) -> (&'static str, Vec<String>) {
    match kind {
        SnbtErrorKind::Expected(c) => ("pattern-mask.error.expected", vec![c.to_string()]),
        SnbtErrorKind::ExpectedValue => ("pattern-mask.error.data-no-value", vec![]),
        SnbtErrorKind::OpenText => ("pattern-mask.error.data-open-text", vec![]),
        SnbtErrorKind::UnknownEscape => ("pattern-mask.error.data-unknown-escape", vec![]),
        SnbtErrorKind::NumberOutOfRange => ("pattern-mask.error.data-number", vec![]),
        SnbtErrorKind::WrongArrayEntry => ("pattern-mask.error.data-array-entry", vec![]),
        SnbtErrorKind::TrailingText => ("pattern-mask.error.data-trailing-text", vec![]),
        SnbtErrorKind::TooDeep => ("pattern-mask.error.too-deep", vec![]),
        SnbtErrorKind::TooLarge => ("pattern-mask.error.data-too-large", vec![]),
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?} at byte {}", self.kind, self.at.start)
    }
}

impl std::error::Error for ParseError {}
