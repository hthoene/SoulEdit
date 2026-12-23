//! Commands for biomes.

use souledit_core::common::pos::BlockBox;
use soulkit::area;
use soulkit::message::Message;

use crate::edit::Region;
use crate::{Call, Command, Failure};

area! { Command: biomeinfo, biomelist, replacebiome, setbiome }

#[cfg(test)]
mod tests;

/// The block the player is in, or the selection.
fn region(call: &Call<'_>, here: bool) -> Result<Region, Failure> {
    if !here {
        return call.region();
    }
    let (Some(at), Some(world)) = (call.host.position(), call.host.world()) else {
        return Err(Message::new("common.players-only").into());
    };
    call.region_of(world, std::sync::Arc::new(BlockBox::new(at, at)))
}
