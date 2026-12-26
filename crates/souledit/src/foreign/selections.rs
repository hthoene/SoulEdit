//! The selections of players for other plugins: reading and setting them, and telling that one has
//! changed. Nobody pays for the last one while nobody listens: then nothing is noted.

use std::sync::{Arc, OnceLock};

use souledit_api::{
    self as api, InWorld, MOST_CORNERS, MOST_POINTS, SELECTION_CHANGED, Select, Selected,
    SelectionChanged, SelectionKind,
};
use souledit_commands::exchange::{area, bounds, deselect, select};
use souledit_commands::session::{Sender, Sessions, Slot};
use souledit_core::common::pos::{BlockBox, BlockPos};
use souledit_core::common::shape::{
    ConvexSelection, CuboidSelection, CylinderSelection, EllipsoidSelection, ExtendSelection,
    PolygonSelection, Selection, SelectionKind as Kind, SphereSelection,
};
use soulkit_api::{Fault, Reason, Refused};
use soulkit_server::api::{Tell, area as read_area, shape};
use soulkit_server::sdk::prelude::*;
use soulkit_server::sdk::{BlockPos as SdkBlock, Concurrent, has_handlers, raw};
use soulkit_server::worlds;

use super::words::wrong;
use crate::exchange;
use crate::plugin::SoulEdit;
use crate::server::Shared;

/// Tells other plugins what players select.
#[derive(Debug)]
pub struct Selections {
    /// The number of the event.
    kind: OnceLock<u32>,
    told: Tell<SelectionChanged>,
}

impl Default for Selections {
    fn default() -> Self {
        Self {
            kind: OnceLock::new(),
            told: Tell::new(SELECTION_CHANGED),
        }
    }
}

impl Selections {
    /// Looks who listens whenever that changes. In `load`.
    pub fn follow(&self, load: &mut Load<SoulEdit, Concurrent>) -> Result<()> {
        let kind = raw::events::kind_of(SELECTION_CHANGED.name())?;
        self.kind.get_or_init(|| kind);
        load.on::<event::HandlersChanged>().handle(|plugin, _, _| {
            let shared = &plugin.shared;
            shared.foreign.selections.look(&shared.state.sessions);
            Ok(())
        })?;
        Ok(())
    }

    /// Has changes noted if somebody listens.
    pub fn look(&self, sessions: &Sessions) {
        let is_heard = |&kind: &u32| has_handlers(kind).unwrap_or(false);
        sessions.watch_selections(self.kind.get().is_some_and(is_heard));
    }

    /// Tells what has changed for a player, a moment later. `by` is the plugin that has done it.
    pub fn tell(&self, slot: &Slot, by: Option<&str>) {
        let Sender::Player(player) = slot.sender() else {
            return;
        };
        for (world, now) in slot.selection_changes() {
            let by = by.map(str::to_owned);
            let now = selected(world, now.as_ref());
            let changed = SelectionChanged::new(Uuid::from_u128(player), by, now);
            self.told.add(changed);
        }
    }

    /// Tells the rest at once. In `disable`.
    pub fn finish(&self, ctx: &Ctx<'_>) {
        self.told.finish(ctx);
    }
}

/// What a player has selected.
pub fn get(shared: &Arc<Shared>, ctx: &Ctx<'_>, asked: InWorld) -> Result<Selected, Fault> {
    let slot = present(shared, asked.player)?;
    let world = world(&slot, ctx, asked.world)?;
    let selection = slot.with(|session| session.selections.get(&world).cloned());
    let selection = selection.filter(Selection::is_begun);
    Ok(selected(world, selection.as_ref()))
}

/// Selects something for a player, or nothing.
pub fn set(shared: &Arc<Shared>, ctx: &Ctx<'_>, by: &str, wanted: Select) -> Result<(), Fault> {
    let given = match (wanted.area.as_ref().and_then(read_area), wanted.selection) {
        (Some(_), Some(_)) => {
            return Err(wrong("selection", "there is an area already"));
        }
        (Some((there, _)), None) if wanted.world.as_deref().is_some_and(|world| world != there) => {
            return Err(wrong("world", "the area is in another one"));
        }
        (Some((world, area)), None) => Some((Some(world.to_owned()), Ok(area))),
        (None, Some(selection)) => Some((wanted.world.clone(), Err(read(selection)?))),
        (None, None) => None,
    };
    let slot = present(shared, wanted.player)?;
    let there = given.as_ref().and_then(|(there, _)| there.clone());
    let world = world(&slot, ctx, there.or(wanted.world))?;
    exchange::change(shared, &slot, by, |all| match given {
        None => deselect(all, &world),
        Some((_, Ok(area))) => select(all, &world, area),
        Some((_, Err(selection))) => *all.of(&world) = selection,
    })?;
    Ok(())
}

fn present(shared: &Shared, player: Uuid) -> Result<Arc<Slot>, Refused> {
    let slot = shared.state.sessions.present(player.to_u128());
    slot.ok_or_else(|| Refused::new(Reason::Offline, "the player is not in the game"))
}

/// The id of the world that is meant.
fn world(slot: &Slot, ctx: &Ctx<'_>, named: Option<String>) -> Result<String, Refused> {
    let there = match &named {
        Some(name) => worlds::find(name)
            .and_then(worlds::name)
            .map(|world| world.id),
        None => exchange::world(slot, ctx),
    };
    there.ok_or_else(|| {
        let text = match named {
            Some(name) => format!("the world {name} is not loaded"),
            None => "the player is in no world".to_owned(),
        };
        Refused::new(Reason::NotLoaded, text)
    })
}

/// A selection as other plugins get it.
fn selected(world: String, selection: Option<&Selection>) -> Selected {
    let Some(selection) = selection else {
        return Selected::nothing(world);
    };
    let mut selected = Selected::nothing(world);
    selected.selection = Some(told(selection));
    selected.area = area(selection).map(|area| shape(&selected.world, &area));
    selected.bounds = bounds(selection).map(ends);
    selected
}

const fn block(at: BlockPos) -> SdkBlock {
    SdkBlock {
        x: at.x,
        y: at.y,
        z: at.z,
    }
}

fn ends(area: BlockBox) -> Vec<SdkBlock> {
    vec![block(area.min()), block(area.max())]
}

fn told(selection: &Selection) -> api::Selection {
    let new = api::Selection::new;
    let filling = |kind, area: &Option<BlockBox>| api::Selection {
        within: area.map(ends),
        ..new(kind)
    };
    match selection {
        Selection::Cuboid(corners) => api::Selection {
            pos1: corners.first.map(block),
            pos2: corners.second.map(block),
            ..new(SelectionKind::Cuboid)
        },
        Selection::Extend(ExtendSelection(area)) => filling(SelectionKind::Extend, area),
        Selection::Ellipsoid(EllipsoidSelection(area)) => filling(SelectionKind::Ellipsoid, area),
        Selection::Sphere(SphereSelection(EllipsoidSelection(area))) => {
            filling(SelectionKind::Sphere, area)
        }
        Selection::Cylinder(CylinderSelection(area)) => filling(SelectionKind::Cylinder, area),
        Selection::Polygon(PolygonSelection { corners, heights }) => api::Selection {
            corners: Some(corners.iter().map(|corner| corner.to_vec()).collect()),
            heights: Some(heights.to_vec()),
            ..new(SelectionKind::Polygon)
        },
        Selection::Convex(ConvexSelection { points }) => api::Selection {
            points: Some(points.iter().copied().map(block).collect()),
            ..new(SelectionKind::Convex)
        },
        Selection::Fuzzy(_) => new(SelectionKind::Fuzzy),
    }
}

/// A mistake in this field of the selection.
fn wrong_in(field: &str, what: &str) -> Fault {
    wrong(&format!("selection.{field}"), what)
}

/// The selection another plugin has sent.
fn read(sent: api::Selection) -> Result<Selection, Fault> {
    let kind = Kind::parse(sent.kind.word()).filter(|kind| *kind != Kind::Fuzzy);
    let kind = kind.ok_or_else(|| {
        let what = "blocks that were searched cannot be set; `convex` takes points";
        wrong_in("kind", what)
    })?;
    let (corners, box_, polygon, points) = match kind {
        Kind::Cuboid => (true, false, false, false),
        Kind::Polygon => (false, false, true, false),
        Kind::Convex => (false, false, false, true),
        _ => (false, true, false, false),
    };
    for (field, is_given, is_known) in [
        ("pos1", sent.pos1.is_some(), corners),
        ("pos2", sent.pos2.is_some(), corners),
        ("within", sent.within.is_some(), box_),
        ("corners", sent.corners.is_some(), polygon),
        ("heights", sent.heights.is_some(), polygon),
        ("points", sent.points.is_some(), points),
    ] {
        if is_given && !is_known {
            let what = format!("it means nothing for {}", kind.name());
            return Err(wrong_in(field, &what));
        }
    }
    let block = |at: SdkBlock| BlockPos::new(at.x, at.y, at.z);
    let within = match sent.within.as_deref() {
        None => None,
        Some(&[low, high]) => Some(BlockBox::new(block(low), block(high))),
        Some(_) => return Err(wrong_in("within", "it has two corners")),
    };
    Ok(match kind {
        Kind::Cuboid => Selection::Cuboid(CuboidSelection {
            first: sent.pos1.map(block),
            second: sent.pos2.map(block),
        }),
        Kind::Extend => Selection::Extend(ExtendSelection(within)),
        Kind::Ellipsoid => Selection::Ellipsoid(EllipsoidSelection(within)),
        Kind::Sphere => Selection::Sphere(SphereSelection(EllipsoidSelection(within))),
        Kind::Cylinder => Selection::Cylinder(CylinderSelection(within)),
        Kind::Polygon => Selection::Polygon(polygon_of(sent.corners, sent.heights.as_deref())?),
        Kind::Convex => {
            let points = sent.points.unwrap_or_default();
            within_limit(points.len(), MOST_POINTS)?;
            Selection::Convex(ConvexSelection {
                points: points.into_iter().map(block).collect(),
            })
        }
        Kind::Fuzzy => Selection::new(kind),
    })
}

fn polygon_of(
    corners: Option<Vec<Vec<i32>>>,
    heights: Option<&[i32]>,
) -> Result<PolygonSelection, Fault> {
    let corners = corners.unwrap_or_default();
    within_limit(corners.len(), MOST_CORNERS)?;
    let corner = |(index, corner): (usize, Vec<i32>)| {
        let field = format!("corners[{index}]");
        <[i32; 2]>::try_from(corner).map_err(|_| wrong_in(&field, "it has to be x and z"))
    };
    let corners: Result<Vec<_>, _> = corners.into_iter().enumerate().map(corner).collect();
    let corners = corners?;
    let heights = match heights {
        Some(&[a, b]) => [a.min(b), a.max(b)],
        None if corners.is_empty() => [0, 0],
        _ => {
            let what = "it has to be the lowest and the highest layer";
            return Err(wrong_in("heights", what));
        }
    };
    Ok(PolygonSelection { corners, heights })
}

fn within_limit(count: usize, most: usize) -> Result<(), Refused> {
    if count <= most {
        return Ok(());
    }
    let text = format!("a selection from a plugin has at most {most} points");
    Err(Refused::new(Reason::Limit, text).with("limit", u32::try_from(most).unwrap_or(u32::MAX)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOW: SdkBlock = SdkBlock { x: 1, y: 5, z: -3 };
    const HIGH: SdkBlock = SdkBlock { x: 9, y: 13, z: 5 };

    fn every_kind() -> Vec<api::Selection> {
        let new = api::Selection::new;
        let box_ = |kind| api::Selection::filling(kind, [LOW, HIGH]);
        vec![
            api::Selection {
                pos1: Some(HIGH),
                pos2: Some(LOW),
                ..new(SelectionKind::Cuboid)
            },
            box_(SelectionKind::Extend),
            box_(SelectionKind::Ellipsoid),
            box_(SelectionKind::Sphere),
            box_(SelectionKind::Cylinder),
            api::Selection {
                corners: Some(vec![vec![1, -3], vec![9, -3], vec![9, 5]]),
                heights: Some(vec![5, 13]),
                ..new(SelectionKind::Polygon)
            },
            api::Selection {
                points: Some(vec![LOW, HIGH]),
                ..new(SelectionKind::Convex)
            },
        ]
    }

    #[test]
    fn every_kind_comes_back_as_it_was_set() {
        for sent in every_kind() {
            let text = format!("{sent:?}");
            let has_area = matches!(
                sent.kind,
                SelectionKind::Cuboid | SelectionKind::Extend | SelectionKind::Polygon
            );
            let selection = read(sent).unwrap();
            let now = selected("minecraft:overworld".to_owned(), Some(&selection));
            assert_eq!(format!("{:?}", now.selection.unwrap()), text);
            assert_eq!(now.area.is_some(), has_area, "{text}");
            let bounds = now.bounds.unwrap();
            assert_eq!(
                format!("{bounds:?}"),
                format!("{:?}", [LOW, HIGH]),
                "{text}"
            );
        }
        let half = api::Selection {
            pos2: Some(LOW),
            ..api::Selection::new(SelectionKind::Cuboid)
        };
        let half = read(half).unwrap();
        let now = selected("minecraft:overworld".to_owned(), Some(&half));
        assert!(now.selection.is_some() && now.area.is_none() && now.bounds.is_none());
    }

    #[test]
    fn what_cannot_be_set_says_why() {
        let new = api::Selection::new;
        let polygon = |corners, heights| api::Selection {
            corners: Some(corners),
            heights,
            ..new(SelectionKind::Polygon)
        };
        for (sent, what) in [
            (new(SelectionKind::Fuzzy), "field selection"),
            (
                api::Selection {
                    points: Some(vec![LOW]),
                    ..new(SelectionKind::Cuboid)
                },
                "selection.points: it means nothing for cuboid",
            ),
            (
                api::Selection {
                    within: Some(vec![LOW]),
                    ..new(SelectionKind::Sphere)
                },
                "it has two corners",
            ),
            (polygon(vec![vec![1, 2, 3]], None), "selection.corners[0]"),
            (
                polygon(vec![vec![1, 2]], None),
                "the lowest and the highest",
            ),
            (
                polygon(vec![vec![1, 2]; MOST_CORNERS + 1], Some(vec![0, 9])),
                "at most 4096 points",
            ),
        ] {
            let fault = read(sent).unwrap_err().to_string();
            assert!(fault.contains(what), "{fault}");
        }
    }
}
