//! Selections as other plugins read and set them. The texts are those of
//! [`soulkit::selection`].

use souledit_core::common::pos::BlockBox;
use souledit_core::common::shape::{
    ConvexSelection, CuboidSelection, ExtendSelection, PolygonSelection, Selection,
};
use soulkit::selection::{Area, Selection as Shared};

use crate::session::Selections;

/// What is selected in a world, for another plugin; `None` as long as the selection is not
/// complete.
pub fn selected(selections: &Selections, world: &str) -> Option<Shared> {
    let selection = selections.get(world)?;
    selection.region().ok()?;
    let Some(area) = area(selection) else {
        return Some(Shared::Other(selection.kind().name().to_owned()));
    };
    Some(Shared::Area {
        world: world.to_owned(),
        area,
    })
}

/// A complete selection of a kind that has a text.
pub fn area(selection: &Selection) -> Option<Area> {
    match selection {
        Selection::Cuboid(CuboidSelection {
            first: Some(first),
            second: Some(second),
        }) => Some(Area::Cuboid([*first, *second])),
        Selection::Extend(ExtendSelection(Some(area))) => {
            Some(Area::Cuboid([area.min(), area.max()]))
        }
        Selection::Polygon(PolygonSelection { corners, heights }) if corners.len() >= 3 => {
            Some(Area::Polygon {
                heights: *heights,
                corners: corners.clone(),
            })
        }
        _ => None,
    }
}

/// The box around a complete selection.
pub fn bounds(selection: &Selection) -> Option<BlockBox> {
    match selection {
        // Its body takes longer to find than the box.
        Selection::Convex(ConvexSelection { points }) => {
            let points = points.iter().map(|&at| BlockBox::new(at, at));
            points.reduce(|a, b| a.union(&b))
        }
        other => Some(other.region().ok()?.bounds()),
    }
}

/// Selects an area in a world in place of what was selected there.
pub fn select(selections: &mut Selections, world: &str, area: Area) {
    *selections.of(world) = match area {
        Area::Cuboid([first, second]) => Selection::Cuboid(CuboidSelection {
            first: Some(first),
            second: Some(second),
        }),
        Area::Polygon { heights, corners } => {
            Selection::Polygon(PolygonSelection { corners, heights })
        }
    };
}

/// Selects nothing in a world. The kind of the selection stays.
pub fn deselect(selections: &mut Selections, world: &str) {
    let selection = selections.of(world);
    *selection = Selection::new(selection.kind());
}

#[cfg(test)]
mod tests {
    use souledit_core::common::pos::BlockPos;
    use souledit_core::common::shape::SelectionKind;

    use super::*;

    /// What another plugin reads of a selection with these points.
    fn text(kind: SelectionKind, points: &[[i32; 3]]) -> String {
        let mut selections = Selections::default();
        selections.set_default(kind);
        for (index, &[x, y, z]) in points.iter().enumerate() {
            let selection = selections.of("a:b");
            if index == 0 {
                selection.first(BlockPos::new(x, y, z));
            } else {
                selection.second(BlockPos::new(x, y, z), 20).unwrap();
            }
        }
        selected(&selections, "a:b").map_or_else(String::new, |selection| selection.to_string())
    }

    #[test]
    fn boxes_and_polygons_are_told_as_they_are() {
        let points = [[9, 7, 4], [1, 5, -3], [-2, 60, 8]];
        assert_eq!(
            text(SelectionKind::Cuboid, &points[..2]),
            "cuboid a:b 9,7,4 1,5,-3"
        );
        assert_eq!(
            text(SelectionKind::Extend, &points),
            "cuboid a:b -2,5,-3 9,60,8"
        );
        assert_eq!(
            text(SelectionKind::Polygon, &points),
            "poly2d a:b 5 60 9,4 1,-3 -2,8"
        );
        assert_eq!(text(SelectionKind::Sphere, &points[..2]), "other sphere");
        for kind in [SelectionKind::Cuboid, SelectionKind::Fuzzy] {
            assert_eq!(text(kind, &points[..1]), "", "{kind:?}");
        }
        assert_eq!(text(SelectionKind::Polygon, &points[..2]), "");
        assert_eq!(selected(&Selections::default(), "a:b"), None);
    }

    #[test]
    fn what_is_set_is_read_again_and_seen_as_a_change() {
        let mut selections = Selections::default();
        selections.set_default(SelectionKind::Sphere);
        for text in [
            "cuboid a:b 9,7,4 1,5,-3",
            "poly2d a:b 5 60 9,4 1,-3 -2,8",
            "cuboid a:b -2147483648,0,0 2147483647,0,0",
        ] {
            let Ok(Shared::Area { world, area }) = text.parse() else {
                panic!("{text}");
            };
            let version = selections.version();
            select(&mut selections, &world, area);
            assert_ne!(selections.version(), version);
            let read = selected(&selections, "a:b").map(|selection| selection.to_string());
            assert_eq!(read.as_deref(), Some(text));
        }
        assert_eq!(selected(&selections, "other:world"), None);
        deselect(&mut selections, "a:b");
        assert_eq!(selected(&selections, "a:b"), None);
        assert_eq!(selections.get("a:b").unwrap().kind(), SelectionKind::Cuboid);
    }
}
