//! What players have selected, with the functions and the event of SoulEdit.

use souledit_api::{
    Fault, InWorld, SELECTION_CHANGED, SELECTION_GET, SELECTION_SET, SOULEDIT, Select, Selected,
    Selection, SelectionKind,
};
use soulkit_server::sdk::{BlockPos, Ctx, info, prelude::*};

use crate::ArenaPlugin;

/// Hears what everybody selects.
pub fn listen(load: &mut Load<ArenaPlugin>) -> Result<()> {
    SELECTION_CHANGED.listen(load, |_, _, now| {
        let by = now.by.as_deref().unwrap_or("nobody else");
        let what = kind(now.selection.as_ref());
        let around = around(now.bounds.as_deref());
        info!("arena hears: {what} in {}{around}, by {by}", now.world);
        Ok(())
    })?;
    Ok(())
}

fn player(name: &str) -> Result<Uuid, Fault> {
    if name == "nobody" {
        return Ok(Uuid::from_u128(1));
    }
    Ok(Player::find(name)?.uuid())
}

fn kind(selection: Option<&Selection>) -> &str {
    selection.map_or("nothing", |selection| selection.kind.word())
}

fn around(bounds: Option<&[BlockPos]>) -> String {
    let Some(&[low, high]) = bounds else {
        return ", not complete".to_owned();
    };
    let at = |at: BlockPos| format!("{},{},{}", at.x, at.y, at.z);
    format!(" from {} to {}", at(low), at(high))
}

/// Tells what somebody has selected.
pub fn tell(ctx: &Ctx<'_>, name: &str) -> Result<String, Fault> {
    let now: Selected = SOULEDIT.call(ctx, &SELECTION_GET, InWorld::of(player(name)?))?;
    let what = kind(now.selection.as_ref());
    let around = around(now.bounds.as_deref());
    let area = now
        .area
        .map_or("without a text".to_owned(), |area| area.to_string());
    Ok(format!("{what} in {}{around}, {area}", now.world))
}

/// Selects something of the kind that `fields` begins with; the name of a world can follow.
pub fn choose(ctx: &Ctx<'_>, name: &str, fields: &str) -> Result<String, Fault> {
    let (kind, world) = fields.split_once(' ').unwrap_or((fields, ""));
    let block = |x, y, z| BlockPos { x, y, z };
    let corners = [block(1, 70, 1), block(9, 78, 9)];
    let selection = match SelectionKind::from(kind) {
        _ if kind == "nothing" => None,
        SelectionKind::Cuboid => Some(Selection {
            pos1: Some(corners[1]),
            ..Selection::new(SelectionKind::Cuboid)
        }),
        SelectionKind::Polygon => Some(Selection {
            corners: Some(vec![vec![1, 1], vec![9, 1], vec![9, 9]]),
            heights: Some(vec![70, 78]),
            ..Selection::new(SelectionKind::Polygon)
        }),
        SelectionKind::Convex => Some(Selection {
            points: Some(vec![corners[0], block(9, 70, 5), corners[1]]),
            ..Selection::new(SelectionKind::Convex)
        }),
        kind => Some(Selection::filling(kind, corners)),
    };
    let wanted = Select {
        player: player(name)?,
        world: (!world.is_empty()).then(|| world.to_owned()),
        area: None,
        selection,
    };
    SOULEDIT.call(ctx, &SELECTION_SET, wanted)?;
    Ok("done".to_owned())
}
