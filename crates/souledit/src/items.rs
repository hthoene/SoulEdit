//! The blocks that items place.

use souledit_core::common::nbt::{Limits, Tag, parse};
use souledit_core::common::state::{StateId, StateTable};
use soulkit_server::sdk::abi::{block_state, status};
use soulkit_server::sdk::prelude::*;
use soulkit_server::sdk::{Error, item_type};

/// The component that names values for the block, `{axis:"x"}`.
const STATE: &str = "minecraft:block_state";
/// More than the values of any block take.
const LIMITS: Limits = Limits::of_bytes(1 << 16);

/// The block an item places: its default state with the values the item names. `None` for an empty
/// slot and for items that place none.
pub fn block_of(item: &ItemStack, states: &StateTable) -> Result<Option<StateId>> {
    if item.is_empty() {
        return Ok(None);
    }
    let placed = item_type(item.kind()?)?.block_state;
    if placed == block_state::NONE {
        return Ok(None);
    }
    let state = StateId::new(placed);
    let Some((state, block)) = state.and_then(|state| Some((state, states.block_of(state)?)))
    else {
        return Ok(None);
    };
    let named = match item.component(STATE) {
        Ok(text) => text,
        Err(e) if e.status() == status::NOT_FOUND => return Ok(Some(state)),
        Err(e) => return Err(e),
    };
    let Ok(Tag::Compound(named)) = parse(&named, LIMITS) else {
        return Err(Error::msg(format!("{STATE} is {named}")));
    };
    // The game passes over what the block does not have.
    Ok(Some(named.iter().fold(state, |state, (name, value)| {
        let Tag::String(value) = value else {
            return state;
        };
        let property = block.property(name);
        let changed = property.and_then(|property| block.with(state, property, value));
        changed.unwrap_or(state)
    })))
}
