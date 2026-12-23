//! What the commands that change the selection have in common.

use souledit_core::common::pos::BlockPos;
use souledit_core::common::shape::{Click, Selection, SelectionError, SelectionKind, Sides};

use super::fuzzy;
use crate::common::direction::Direction;
use crate::common::kind::Whole;
use crate::common::message::Message;
use crate::edit::grouped;
use crate::limits::Limit;
use crate::session::{Which, explain_selection};
use crate::{Answer, Call, Failure, Outcome};

/// The largest distance a side moves: across the whole world.
pub const FARTHEST: i32 = 60_000_000;

/// Blocks by which all sides move.
pub const DISTANCE: Whole<i32> = Whole(0, FARTHEST);

/// A point as `x, y, z`.
pub fn shown(at: BlockPos) -> String {
    format!("{}, {}, {}", at.x, at.y, at.z)
}

/// The given point or where the player stands.
pub fn point(call: &Call<'_>, given: Option<BlockPos>) -> Result<BlockPos, Message> {
    given
        .or_else(|| call.host.position())
        .ok_or_else(|| Message::new("selection.needs-coordinates"))
}

/// Sets a point, by click or by command.
pub fn click(call: &Call<'_>, which: Which, at: BlockPos) -> Answer {
    let world = call.world()?;
    let kind = call.session.with(|session| {
        let selections = &session.selections;
        selections
            .get(&world)
            .map_or(selections.default_kind(), Selection::kind)
    });
    if kind == SelectionKind::Fuzzy {
        return fuzzy::search(call, world, which, at);
    }
    let (line, selection) = set(call, which, at)?;
    Ok(with_volume(vec![line], &selection))
}

/// Sets a point; answers with what is told about it and the selection as it is then.
pub fn set(call: &Call<'_>, which: Which, at: BlockPos) -> Result<(Message, Selection), Failure> {
    let world = call.world()?;
    let most = usize::try_from(call.limits().get(Limit::Points)).unwrap_or(usize::MAX);
    let (click, selection) = call.session.change(|session| {
        let selection = session.selections.of(&world);
        let click = match which {
            Which::First => Ok(selection.first(at)),
            Which::Second => selection.second(at, most),
        };
        (click, selection.clone())
    });
    let line = match click.map_err(explain_selection)? {
        Click::Changed => describe(&selection, which).arg(shown(at)),
        Click::Unchanged => Message::new("selection.same").arg(shown(at)),
        Click::Search => return Err(Message::new("selection.fuzzy.one-point").into()),
    };
    Ok((line, selection))
}

fn describe(selection: &Selection, which: Which) -> Message {
    let key = match (selection.kind(), which) {
        (SelectionKind::Cuboid | SelectionKind::Fuzzy, Which::First) => "selection.first",
        (SelectionKind::Cuboid | SelectionKind::Fuzzy, Which::Second) => "selection.second",
        (SelectionKind::Extend, Which::First) => "selection.started",
        (SelectionKind::Extend, Which::Second) => "selection.extended",
        (SelectionKind::Polygon | SelectionKind::Convex, _) => {
            return Message::new("selection.point").arg(selection.points().len());
        }
        (_, Which::First) => "selection.center",
        (_, Which::Second) => "selection.radius",
    };
    Message::new(key)
}

/// Adds the number of blocks to the last line, if the selection is complete. Boxes are counted at
/// once, other shapes off the tick.
pub fn with_volume(mut lines: Vec<Message>, selection: &Selection) -> Outcome {
    let Ok(region) = selection.region() else {
        return Outcome::Reply(lines);
    };
    let is_box = matches!(selection, Selection::Cuboid(_) | Selection::Extend(_));
    let finish = move || {
        let volume = Message::new("selection.volume").arg(grouped(region.volume()));
        let last = lines.pop().into_iter();
        lines.push(Message::join(last.chain([volume])));
        lines
    };
    if is_box {
        Outcome::Reply(finish())
    } else {
        Outcome::Later(Box::new(move |_| finish()))
    }
}

/// Changes the whole selection. An error leaves it as it was.
pub fn reshape(
    call: &Call<'_>,
    done: Message,
    change: impl FnOnce(&mut Selection) -> Result<(), SelectionError>,
) -> Answer {
    let world = call.world()?;
    let changed = call.session.change(|session| {
        let selection = session.selections.of(&world);
        change(selection).map(|()| selection.clone())
    });
    let selection = changed.map_err(explain_selection)?;
    Ok(with_volume(vec![done], &selection))
}

/// The given directions or where the player looks.
pub fn towards(call: &Call<'_>, given: Option<Vec<Direction>>) -> Result<Vec<Direction>, Message> {
    if let Some(directions) = given {
        return Ok(directions);
    }
    let view = call.host.view();
    let view = view.ok_or_else(|| Message::new("common.needs-view"))?;
    Ok(vec![Direction::ahead(view)])
}

/// The changes for several directions as one, so that a shape that only changes evenly can take
/// `north,south`.
pub fn together(directions: &[Direction], change: impl Fn([i32; 3]) -> Sides) -> Sides {
    let add = |a: [i32; 3], b: [i32; 3]| std::array::from_fn(|i| a[i].saturating_add(b[i]));
    let changes = directions.iter().map(|direction| change(direction.step()));
    changes.fold(Sides::default(), |sum, next| Sides {
        low: add(sum.low, next.low),
        high: add(sum.high, next.high),
    })
}
