//! `//ores`: veins of all usual ores in the selection.

use souledit_core::op::Lode;
use soulkit::command::Kind;
use soulkit::message::Message;

use super::ore::mine;
use crate::blocks::{BlockMask, BlockPattern};
use crate::ores::Ore;
use crate::{Call, Command};

/// The veins of an entry of the configuration.
fn lode(call: &Call<'_>, name: &str, ore: &Ore) -> Result<Lode, Message> {
    let wrong = |what| Message::new("generation.ores.wrong").arg(name).arg(what);
    let mask = BlockMask.parse(&ore.mask, call.host);
    let pattern = BlockPattern.parse(&ore.pattern, call.host);
    Ok(Lode {
        mask: mask
            .map_err(|fault| wrong(fault.what))?
            .into_mask(&call.context()?.states),
        pattern: pattern.map_err(|fault| wrong(fault.what))?,
        size: ore.size,
        attempts: ore.frequency,
        percent: ore.rarity,
        heights: ore.min_y.min(ore.max_y)..=ore.min_y.max(ore.max_y),
    })
}

pub const COMMAND: Command =
    Command::with(&["/ores"], "souledit.generation.ore", |_, call| {
        let region = call.region()?;
        let ores = &call.settings.ores.0;
        if ores.is_empty() {
            return Err(Message::new("generation.ores.none").into());
        }
        let lodes = ores.iter().map(|(name, ore)| lode(call, name, ore));
        mine(call, region, lodes.collect::<Result<_, _>>()?)
    })
    .text("generation.ores");
