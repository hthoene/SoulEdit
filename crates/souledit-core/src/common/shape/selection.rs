//! What all kinds of selections have in common.

use std::sync::Arc;

use super::{Region, Selection, SelectionKind, Sides};
use crate::common::pos::{BlockBox, BlockPos};

/// Declares the module of each kind of selection and lists them.
macro_rules! selections {
    ($($(#[$doc:meta])* $kind:ident: $module:ident::$type:ident = $name:literal, $aliases:expr;)*) => {
        $(mod $module;)*

        /// The kinds of selections.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum SelectionKind {
            $($(#[$doc])* $kind,)*
        }

        impl SelectionKind {
            /// All of them, in the order players see.
            pub const ALL: &[Self] = &[$(Self::$kind),*];

            /// The name players type.
            pub const fn name(self) -> &'static str {
                match self { $(Self::$kind => $name),* }
            }

            /// Other names for it.
            pub const fn aliases(self) -> &'static [&'static str] {
                match self { $(Self::$kind => &$aliases),* }
            }

            /// The selection of this kind that fills `area`, if there is one. `is_box` tells that
            /// the area is the selection to convert and not only a box around it.
            fn filling(self, area: BlockBox, is_box: bool) -> Option<Selection> {
                use selection::Select;
                match self {
                    $(Self::$kind => $module::$type::filling(area, is_box).map(Selection::$kind)),*
                }
            }
        }

        /// The points somebody selected, complete or not, and the rules of their kind.
        #[derive(Clone, Debug, PartialEq)]
        pub enum Selection {
            $($(#[$doc])* $kind($module::$type),)*
        }

        impl Selection {
            /// A selection without points.
            pub fn new(kind: SelectionKind) -> Self {
                match kind { $(SelectionKind::$kind => Self::$kind(Default::default())),* }
            }

            /// Its kind.
            pub const fn kind(&self) -> SelectionKind {
                match self { $(Self::$kind(_) => SelectionKind::$kind),* }
            }

            fn rules(&self) -> &dyn selection::Select {
                match self { $(Self::$kind(points) => points),* }
            }

            fn rules_mut(&mut self) -> &mut dyn selection::Select {
                match self { $(Self::$kind(points) => points),* }
            }
        }
    };
}
pub(super) use selections;

/// What a click did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Click {
    /// The selection is another one now.
    Changed,
    /// The selection was like that before.
    Unchanged,
    /// The caller has to search the blocks connected to the clicked one and hand them to the
    /// [`FuzzySelection`](super::FuzzySelection).
    Search,
}

/// Why a selection has no region or stays as it is. A failed change leaves it untouched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionError {
    /// The first corner is not set.
    MissingFirst,
    /// The second corner is not set.
    MissingSecond,
    /// The centre is not set.
    MissingCenter,
    /// More points are needed.
    MissingPoints {
        /// Points set so far.
        placed: usize,
        /// Points needed at least.
        needed: usize,
    },
    /// No blocks were searched or found yet.
    MissingBlocks,
    /// It already has as many points as allowed.
    TooManyPoints {
        /// The points allowed.
        limit: usize,
    },
    /// This kind only changes its size up and down.
    OnlyUpAndDown,
    /// This kind only changes its size by the same amount on opposite sides.
    OnlyBothSides,
    /// This kind does not change its size.
    FixedSize,
    /// This kind does not move.
    FixedPlace,
    /// Less than one block would be left.
    TooSmall,
    /// It would leave the range of coordinates.
    TooFar,
}

/// The rules of one kind of selection.
pub trait Select {
    /// The first click (left).
    fn first(&mut self, pos: BlockPos) -> Click;

    /// The second click (right), with at most `max_points` points in all.
    fn second(&mut self, pos: BlockPos, max_points: usize) -> Result<Click, SelectionError>;

    /// The points set so far, in the order of the clicks.
    fn points(&self) -> Vec<BlockPos>;

    /// The selected blocks.
    fn region(&self) -> Result<Arc<dyn Region>, SelectionError>;

    /// Moves the sides.
    fn resize(&mut self, sides: &Sides) -> Result<(), SelectionError>;

    /// Moves all of it.
    fn shift(&mut self, by: [i32; 3]) -> Result<(), SelectionError>;

    /// Whether the region is its own bounding box.
    fn is_box(&self) -> bool {
        false
    }

    /// See [`SelectionKind::filling`].
    fn filling(_area: BlockBox, _is_box: bool) -> Option<Self>
    where
        Self: Sized,
    {
        None
    }
}

impl SelectionKind {
    /// The kind with this name or alias.
    pub fn parse(name: &str) -> Option<Self> {
        let known = |kind: &Self| kind.name() == name || kind.aliases().contains(&name);
        Self::ALL.iter().copied().find(known)
    }
}

impl Selection {
    /// The first click (left): a corner or centre, or a new start with this point.
    pub fn first(&mut self, pos: BlockPos) -> Click {
        self.rules_mut().first(pos)
    }

    /// The second click (right). Kinds with a list of points accept at most `max_points`.
    pub fn second(&mut self, pos: BlockPos, max_points: usize) -> Result<Click, SelectionError> {
        self.rules_mut().second(pos, max_points)
    }

    /// Whether anything is selected so far.
    pub fn is_begun(&self) -> bool {
        match self {
            Self::Fuzzy(found) => found.0.is_some(),
            other => !other.points().is_empty(),
        }
    }

    /// The points to mark, in the order of the clicks.
    pub fn points(&self) -> Vec<BlockPos> {
        self.rules().points()
    }

    /// The selected blocks, or what is missing.
    pub fn region(&self) -> Result<Arc<dyn Region>, SelectionError> {
        self.rules().region()
    }

    /// Moves the sides, as far as the kind allows it.
    pub fn resize(&mut self, sides: &Sides) -> Result<(), SelectionError> {
        self.rules_mut().resize(sides)
    }

    /// Moves the whole selection.
    pub fn shift(&mut self, by: [i32; 3]) -> Result<(), SelectionError> {
        self.rules_mut().shift(by)
    }

    /// As another kind: a box around any complete selection, or the round shape or polygon that
    /// fills a box. What cannot be converted starts empty.
    #[must_use]
    pub fn converted(&self, to: SelectionKind) -> Self {
        if self.kind() == to {
            return self.clone();
        }
        let area = self.region().ok().map(|region| region.bounds());
        area.and_then(|area| to.filling(area, self.rules().is_box()))
            .unwrap_or_else(|| Self::new(to))
    }
}

/// Puts `new` in place of the old value.
pub(super) fn put<T: PartialEq>(old: &mut T, new: T) -> Click {
    if *old == new {
        return Click::Unchanged;
    }
    *old = new;
    Click::Changed
}

/// A block moved by `by`, unless that leaves the range of numbers.
pub(super) fn moved(pos: BlockPos, by: [i32; 3]) -> Result<BlockPos, SelectionError> {
    let add = |a: i32, b: i32| a.checked_add(b).ok_or(SelectionError::TooFar);
    Ok(BlockPos::new(
        add(pos.x, by[0])?,
        add(pos.y, by[1])?,
        add(pos.z, by[2])?,
    ))
}

/// Moves the box of a selection that is kept as one.
pub(super) fn shift_box(area: &mut BlockBox, by: [i32; 3]) -> Result<(), SelectionError> {
    *area = BlockBox::new(moved(area.min(), by)?, moved(area.max(), by)?);
    Ok(())
}

/// The block in the middle of a box; of two the lower one.
pub(super) fn middle(area: &BlockBox) -> BlockPos {
    let [x, y, z] = area.size().map(|size| (size - 1) / 2);
    let min = area.min();
    BlockPos::new(
        min.x.saturating_add_unsigned(x),
        min.y.saturating_add_unsigned(y),
        min.z.saturating_add_unsigned(z),
    )
}
