//! What a player has selected: the functions and the event of the interface, and the older way over a
//! placeholder and an event that goes without it.

use soulkit_api::sdk::{BlockPos, Ctx, Result, Uuid, raw, services};
use soulkit_api::{Event, Function, Shape, record, words};

/// For authors who use another language.
#[cfg(test)]
pub(crate) const ABOUT: &str = "\
What `//sel`, `//pos1` and clicks with the wand select, one selection for each world.

- **`selection.get`** reads it, whatever kind it is, and says as well how far it reaches. For a plugin \
  that only needs a box, `bounds` is enough.
- **`selection.set`** sets it as if the player had done it: they see the outline, and it is saved. What \
  `selection.get` answers under `selection` can be sent as it is. All kinds can be set **but for `fuzzy`**: its \
  blocks come from a search in the world, so they are neither told nor taken; `convex` stands for a \
  body of your own.
- **`souledit:selection`** tells that a selection has changed, a moment later, whoever has changed it. \
  Clicks that change nothing are not told, nor is the selection of a player who joins. A plugin hears of \
  its own changes, too; `by` names it. SoulEdit prepares this event only while somebody listens.
- **All three are there since version 1.1** of the interface.

**Without the interface,** the placeholder `%souledit_selection%` gives the area as text, in the same form as \
`area` above; `other <shape>` stands for one without a text, such as a sphere, and nothing for no selection. \
To set it, fire the event `souledit:select` with the player's UUID, a space and the area as text; \
without an area the selection is removed. The event counts as cancelled if that was done.";

/// The most corners of a polygon that can be set.
pub const MOST_CORNERS: usize = 4096;
/// The most points of a convex body that can be set.
pub const MOST_POINTS: usize = 1000;

words! {
    /// The kinds of selections, as `//sel` names them.
    pub enum SelectionKind {
        /// A box between two corners: `pos1`, `pos2`.
        Cuboid = "cuboid",
        /// A box that grows with each click: `within`.
        Extend = "extend",
        /// A polygon seen from above: `corners`, `heights`.
        Polygon = "poly",
        /// An ellipsoid: `within`.
        Ellipsoid = "ellipsoid",
        /// A sphere: `within`.
        Sphere = "sphere",
        /// An upright cylinder: `within`.
        Cylinder = "cyl",
        /// The convex hull of points: `points`.
        Convex = "convex",
        /// Connected blocks that were searched. It has no more fields and cannot be set.
        Fuzzy = "fuzzy",
    }
}

record! {
    /// What is selected, complete or not. Which fields there are depends on `kind`.
    pub struct Selection {
        /// Its kind.
        kind: SelectionKind,
        /// With `cuboid`: the first corner, as soon as it is set.
        pos1: Option<BlockPos>,
        /// With `cuboid`: the second corner, as soon as it is set.
        pos2: Option<BlockPos>,
        /// With `extend`, `ellipsoid`, `sphere` and `cyl`: the lowest and the highest corner of the
        /// box it fills. It says where the middle is and how large the radii are.
        within: Option<Vec<BlockPos>>,
        /// With `poly`: x and z of each corner in order. At most 4096, and complete with 3.
        corners: Option<Vec<Vec<i32>>>,
        /// With `poly`: the lowest and the highest layer.
        heights: Option<Vec<i32>>,
        /// With `convex`: the points it goes around. At most 1000 can be set.
        points: Option<Vec<BlockPos>>,
    }
}

impl Selection {
    /// One without points. The fields its kind has are yours to fill.
    pub const fn new(kind: SelectionKind) -> Self {
        Self {
            kind,
            pos1: None,
            pos2: None,
            within: None,
            corners: None,
            heights: None,
            points: None,
        }
    }

    /// One that fills the box between two corners: `extend`, `ellipsoid`, `sphere` or `cyl`.
    pub fn filling(kind: SelectionKind, corners: [BlockPos; 2]) -> Self {
        Self {
            within: Some(corners.to_vec()),
            ..Self::new(kind)
        }
    }
}

record! {
    /// Whose selection.
    pub struct InWorld {
        /// The player, who has to be in the game.
        player: Uuid,
        /// The id of the world. Missing: the one their commands work in, which is the one they are in
        /// or the one chosen with `//world`.
        world: Option<String>,
    }
}

impl InWorld {
    /// In the world their commands work in.
    pub const fn of(player: Uuid) -> Self {
        Self {
            player,
            world: None,
        }
    }
}

record! {
    /// What a player has selected in a world.
    #[non_exhaustive]
    pub struct Selected {
        /// The id of the world.
        world: String,
        /// The selection, also one that is not complete. Missing if nothing is selected.
        selection: Option<Selection>,
        /// The same as text for functions that take an `area`, if it is a complete `cuboid`, `extend` or
        /// `poly`. There is no such text for the other kinds.
        area: Option<Shape>,
        /// The lowest and the highest corner of the box around it, as soon as it is complete, of
        /// whatever kind it is.
        bounds: Option<Vec<BlockPos>>,
    }
}

impl Selected {
    /// Nothing in this world.
    pub fn nothing(world: impl Into<String>) -> Self {
        Self {
            world: world.into(),
            selection: None,
            area: None,
            bounds: None,
        }
    }
}

record! {
    /// What a player shall have selected: `area` or `selection`, or nothing.
    pub struct Select {
        /// The player, who has to be in the game.
        player: Uuid,
        /// The id of the world. Missing: that of `area`, or the one their commands work in.
        world: Option<String>,
        /// An area as text, as other functions take it.
        area: Option<Shape>,
        /// A selection of any kind but `fuzzy`. It may be incomplete: then the player goes on with it.
        selection: Option<Selection>,
    }
}

record! {
    /// The selection of a player has changed.
    #[non_exhaustive]
    pub struct SelectionChanged {
        /// The player.
        player: Uuid,
        /// The id of the plugin that has set it. Missing if the player has.
        by: Option<String>,
        /// The id of the world.
        world: String,
        /// The selection now, also one that is not complete. Missing if nothing is selected any more.
        selection: Option<Selection>,
        /// The same as text, if it is a complete `cuboid`, `extend` or `poly`.
        area: Option<Shape>,
        /// The lowest and the highest corner of the box around it, as soon as it is complete.
        bounds: Option<Vec<BlockPos>>,
    }
}

impl SelectionChanged {
    /// This is selected now, by the player or a plugin.
    pub fn new(player: Uuid, by: Option<String>, now: Selected) -> Self {
        Self {
            player,
            by,
            world: now.world,
            selection: now.selection,
            area: now.area,
            bounds: now.bounds,
        }
    }
}

/// `selection.get`: what a player has selected, of whatever kind.
pub const SELECTION_GET: Function<InWorld, Selected> = Function::open(
    "selection.get",
    "What a player has selected. Refused with `offline` if they are not in the game, with `busy` while \
     their session is still being loaded, and with `not-loaded` if there is no such world.",
);

/// `selection.set`: selects something for a player, or removes their selection.
pub const SELECTION_SET: Function<Select, ()> = Function::change(
    "selection.set",
    "Selects something for a player in place of what was selected there. Without `area` and `selection` nothing \
     is selected any more, and the kind stays. `max-points` of the player does not count. Refused with \
     `offline`, `busy` and `not-loaded` as `selection.get`, and with `limit` for more than 4096 corners \
     or 1000 points.",
);

/// The selection of a player has changed. Told a moment later.
pub const SELECTION_CHANGED: Event<SelectionChanged> = Event::new(
    "souledit:selection",
    "The selection of a player has changed.",
);

/// What a player who is in the game has selected in the world their commands work in. `None` without
/// a selection or without `SoulEdit`; [`Shape::Other`] for one that is no cuboid and no polygon.
pub fn selection(player: Uuid) -> Result<Option<Shape>> {
    let text = services::placeholder("souledit", "selection", Some(player))?;
    let text = text.filter(|text| !text.is_empty());
    Ok(text.map(|text| text.parse()).transpose()?)
}

/// Selects an area for a player who is in the game, or removes their selection. `false` if that was
/// not possible: they are not there, the world is not loaded, or there is no `SoulEdit`.
pub fn select(ctx: &Ctx<'_>, player: Uuid, area: Option<&Shape>) -> Result<bool> {
    let area = area.map_or_else(String::new, ToString::to_string);
    let request = format!("{:032x} {area}", player.to_u128());
    let kind = raw::events::kind_of("souledit:select")?;
    ctx.fire(kind, request.as_bytes())
}
