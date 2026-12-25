//! What a player has selected: one selection for each world.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use souledit_core::common::pos::{BlockBox, BlockPos};
use souledit_core::common::shape::{
    ConvexSelection, CuboidSelection, CylinderSelection, EllipsoidSelection, ExtendSelection,
    PolygonSelection, Selection, SelectionError, SelectionKind, Shape, SphereSelection,
};

use soulkit::message::Message;

/// The selections of a session by the ids of their worlds.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(from = "Saved", into = "Saved")]
pub struct Selections {
    worlds: BTreeMap<String, Selection>,
    /// The kind of a selection in a world that has had none.
    default: SelectionKind,
    /// The mask of `//sel fuzzy=<mask>`; without one it takes the kind of the clicked block.
    pub fuzzy_mask: Option<String>,
    /// Whether the outline is shown; `None` as the settings say.
    pub drawn: Option<bool>,
    /// Whether the item of the wand works like any other.
    pub wand_off: bool,
    version: u64,
    /// What was selected before the changes nobody has been told of, by world; `None` as long as
    /// nobody wants to know.
    before: Option<BTreeMap<String, Option<Selection>>>,
}

impl Default for Selections {
    fn default() -> Self {
        Self {
            worlds: BTreeMap::new(),
            default: SelectionKind::Cuboid,
            fuzzy_mask: None,
            drawn: None,
            wand_off: false,
            version: 0,
            before: None,
        }
    }
}

/// Which of the two clicks sets a point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    /// Left click and `//pos1`.
    First,
    /// Right click and `//pos2`.
    Second,
}

impl Selections {
    /// The selection in a world, if there has been any.
    pub fn get(&self, world: &str) -> Option<&Selection> {
        self.worlds.get(world)
    }

    /// The selection in a world, to change it.
    pub fn of(&mut self, world: &str) -> &mut Selection {
        self.version += 1;
        if let Some(before) = &mut self.before
            && !before.contains_key(world)
        {
            before.insert(world.to_owned(), self.worlds.get(world).cloned());
        }
        let new = || Selection::new(self.default);
        self.worlds.entry(world.to_owned()).or_insert_with(new)
    }

    /// Notes from now on what changes.
    pub(super) fn watch(&mut self) {
        self.before.get_or_insert_default();
    }

    /// The worlds with another selection than when this was asked last, and that selection; `None` if
    /// nothing is selected there any more.
    pub(super) fn changes(&mut self) -> Vec<(String, Option<Selection>)> {
        let before = self.before.take().unwrap_or_default();
        let begun = |selection: Option<&Selection>| selection.filter(|one| one.is_begun()).cloned();
        let changes = before.into_iter().filter_map(|(world, was)| {
            let now = begun(self.worlds.get(&world));
            (now != begun(was.as_ref())).then_some((world, now))
        });
        changes.collect()
    }

    /// Chooses the kind of selections in worlds that have had none.
    pub fn set_default(&mut self, kind: SelectionKind) {
        self.default = kind;
    }

    /// The kind of a selection in a world that has had none.
    pub const fn default_kind(&self) -> SelectionKind {
        self.default
    }

    /// A number that is another one after every change.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// The first position in a world.
    pub fn first(&self, world: &str) -> Option<BlockPos> {
        match self.get(world)? {
            Selection::Cuboid(corners) => corners.first,
            other => other.points().first().copied(),
        }
    }

    /// The selected blocks of a world. The error says what is missing.
    pub fn shape(&self, world: &str) -> Result<Arc<dyn Shape>, Message> {
        let selection = self.get(world);
        let selection = selection.ok_or_else(|| Message::new("common.selection.none"))?;
        Ok(selection.region().map_err(explain)?)
    }
}

/// What is wrong with a selection, and what to do.
pub fn explain(error: SelectionError) -> Message {
    let count = |n: usize| Message::from(n);
    match error {
        SelectionError::MissingFirst => Message::new("common.selection.no-first"),
        SelectionError::MissingSecond => Message::new("common.selection.no-second"),
        SelectionError::MissingCenter => Message::new("common.selection.no-center"),
        SelectionError::MissingPoints { placed, needed } => {
            Message::new("common.selection.few-points")
                .arg(count(needed))
                .arg(count(placed))
        }
        SelectionError::MissingBlocks => Message::new("common.selection.no-blocks"),
        SelectionError::TooManyPoints { limit } => {
            Message::new("common.selection.many-points").arg(count(limit))
        }
        SelectionError::OnlyUpAndDown => Message::new("common.selection.only-vertical"),
        SelectionError::OnlyBothSides => Message::new("common.selection.only-even"),
        SelectionError::FixedSize => Message::new("common.selection.fixed-size"),
        SelectionError::FixedPlace => Message::new("common.selection.fixed-place"),
        SelectionError::TooSmall => Message::new("common.selection.too-small"),
        SelectionError::TooFar => Message::new("common.selection.too-far"),
    }
}

/// How selections are stored.
#[derive(Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
struct Saved {
    shape: String,
    fuzzy_mask: Option<String>,
    drawn: Option<bool>,
    wand_off: bool,
    worlds: BTreeMap<String, SavedSelection>,
}

impl Default for Saved {
    fn default() -> Self {
        Selections::default().into()
    }
}

/// A selection by the name of its kind. What the points mean depends on the kind: two corners,
/// lowest and highest corner of a box, or all points in their order.
#[derive(Default, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
struct SavedSelection {
    shape: String,
    points: Vec<Option<[i32; 3]>>,
    /// Lowest and highest block of a polygon.
    #[serde(skip_serializing_if = "Option::is_none")]
    heights: Option<[i32; 2]>,
}

impl From<Selections> for Saved {
    fn from(selections: Selections) -> Self {
        let worlds = selections.worlds.iter();
        Self {
            shape: selections.default.name().to_owned(),
            fuzzy_mask: selections.fuzzy_mask,
            drawn: selections.drawn,
            wand_off: selections.wand_off,
            worlds: worlds
                .map(|(world, selection)| (world.clone(), selection.into()))
                .collect(),
        }
    }
}

impl From<Saved> for Selections {
    fn from(saved: Saved) -> Self {
        let worlds = saved.worlds.into_iter();
        Self {
            worlds: worlds
                .filter_map(|(world, selection)| Some((world, selection.restore()?)))
                .collect(),
            default: SelectionKind::parse(&saved.shape).unwrap_or(SelectionKind::Cuboid),
            fuzzy_mask: saved.fuzzy_mask,
            drawn: saved.drawn,
            wand_off: saved.wand_off,
            version: 0,
            before: None,
        }
    }
}

impl From<&Selection> for SavedSelection {
    fn from(selection: &Selection) -> Self {
        let point = |at: BlockPos| [at.x, at.y, at.z];
        let ends = |area: &Option<BlockBox>| {
            area.map_or_else(Vec::new, |area| {
                vec![Some(point(area.min())), Some(point(area.max()))]
            })
        };
        let mut heights = None;
        let points = match selection {
            Selection::Cuboid(corners) => {
                vec![corners.first.map(point), corners.second.map(point)]
            }
            Selection::Extend(ExtendSelection(area))
            | Selection::Ellipsoid(EllipsoidSelection(area))
            | Selection::Sphere(SphereSelection(EllipsoidSelection(area)))
            | Selection::Cylinder(CylinderSelection(area)) => ends(area),
            Selection::Polygon(polygon) => {
                heights = Some(polygon.heights);
                let corners = polygon.corners.iter();
                corners.map(|&[x, z]| Some([x, 0, z])).collect()
            }
            Selection::Convex(hull) => hull.points.iter().map(|&at| Some(point(at))).collect(),
            // Found blocks are searched again rather than stored.
            Selection::Fuzzy(_) => Vec::new(),
        };
        Self {
            shape: selection.kind().name().to_owned(),
            points,
            heights,
        }
    }
}

impl SavedSelection {
    /// The selection; `None` if its kind is unknown.
    fn restore(self) -> Option<Selection> {
        let block = |[x, y, z]: [i32; 3]| BlockPos::new(x, y, z);
        let at = |index: usize| self.points.get(index).copied().flatten().map(block);
        let area = at(0).zip(at(1)).map(|(low, high)| BlockBox::new(low, high));
        let kind = SelectionKind::parse(&self.shape)?;
        Some(match kind {
            SelectionKind::Cuboid => Selection::Cuboid(CuboidSelection {
                first: at(0),
                second: at(1),
            }),
            SelectionKind::Extend => Selection::Extend(ExtendSelection(area)),
            SelectionKind::Ellipsoid => Selection::Ellipsoid(EllipsoidSelection(area)),
            SelectionKind::Sphere => Selection::Sphere(SphereSelection(EllipsoidSelection(area))),
            SelectionKind::Cylinder => Selection::Cylinder(CylinderSelection(area)),
            SelectionKind::Polygon => {
                let corners = self.points.iter().flatten();
                let [low, high] = self.heights.unwrap_or_default();
                Selection::Polygon(PolygonSelection {
                    corners: corners.map(|&[x, _, z]| [x, z]).collect(),
                    heights: [low.min(high), low.max(high)],
                })
            }
            SelectionKind::Convex => Selection::Convex(ConvexSelection {
                points: self.points.iter().flatten().map(|&at| block(at)).collect(),
            }),
            SelectionKind::Fuzzy => Selection::new(kind),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_is_the_same_after_saving() {
        let points = [[1, 5, -3], [9, 7, 4], [-2, 60, 8], [4, 4, 4]];
        for &kind in SelectionKind::ALL {
            for count in 0..=points.len() {
                let mut selections = Selections::default();
                selections.set_default(kind);
                let selection = selections.of("a");
                for (index, [x, y, z]) in points.into_iter().take(count).enumerate() {
                    let at = BlockPos::new(x, y, z);
                    if index == 0 {
                        selection.first(at);
                    } else {
                        selection.second(at, 20).unwrap();
                    }
                }
                let json = serde_json::to_string(&selections).unwrap();
                let read: Selections = serde_json::from_str(&json).unwrap();
                assert_eq!(read.get("a"), selections.get("a"), "{json}");
                assert_eq!(read.default, kind);
            }
        }
    }

    #[test]
    fn changes_are_known_once_somebody_watches() {
        let at = BlockPos::new(1, 2, 3);
        let mut selections = Selections::default();
        selections.of("a").first(at);
        assert_eq!(selections.changes(), []);
        selections.watch();
        selections.of("a").first(at);
        *selections.of("b") = Selection::new(SelectionKind::Sphere);
        assert_eq!(selections.changes(), []);
        selections.watch();
        selections.of("a").second(at, 20).unwrap();
        selections.of("b").first(at);
        let changes = selections.changes();
        assert_eq!(changes.len(), 2);
        assert_eq!(changes[0].1.as_ref(), selections.get("a"));
        selections.watch();
        *selections.of("a") = Selection::new(SelectionKind::Cuboid);
        assert_eq!(selections.changes(), [("a".to_owned(), None)]);
    }

    #[test]
    fn unknown_kinds_are_left_out() {
        let json = r#"{"shape": "x", "worlds": {"a": {"shape": "x"}, "b": {"shape": "cuboid"}}}"#;
        let read: Selections = serde_json::from_str(json).unwrap();
        assert!(read.get("a").is_none() && read.get("b").is_some());
    }
}
