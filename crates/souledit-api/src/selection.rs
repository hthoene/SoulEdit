//! What a player has selected. No functions of the interface: the server fills in placeholders and
//! passes on events by itself.

use soulkit_api::Shape;
use soulkit_api::sdk::{Ctx, Result, Uuid, raw, services};

/// For authors who use another language.
#[cfg(test)]
pub(crate) const ABOUT: &str = "\
The placeholder `%souledit_selection%` gives the area as text, in the same form as `area` above; \
`other <shape>` stands for one without a text, such as a sphere, and nothing for no selection.

To set it, fire the event `souledit:select` with the player's UUID, a space and the area as text; \
without an area the selection is removed. The event counts as cancelled if that was done.";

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
