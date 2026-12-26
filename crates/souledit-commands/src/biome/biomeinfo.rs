//! `/biomeinfo`: tells which biomes there are.

use std::sync::Arc;

use souledit_core::common::pos::BlockBox;
use souledit_core::op::{BiomeCount, BiomeShares};
use soulkit::arguments;
use soulkit::command::Switch;
use soulkit::message::Message;

use super::region;
use crate::edit::{finished, grouped, missing};
use crate::{Command, NewEdit, Outcome, SoulEdit, Tell};

arguments! {
    struct Input for SoulEdit {
        target: bool = Switch('t'),
        here: bool = Switch('p'),
    }
}

pub const COMMAND: Command = Command::with(&["biomeinfo"], "souledit.biome.info", |given, call| {
        let input = Input::read(given)?;
        let region = if input.target {
            let world = call.host.world();
            let world = world.ok_or_else(|| Message::new("common.players-only"))?;
            let range = call.settings.trace.max_range;
            let at = call.host.target(range);
            let at = at.ok_or_else(|| Message::new("common.no-target").arg(range))?;
            call.region_of(world, Arc::new(BlockBox::new(at, at)))?
        } else {
            region(call, input.here)?
        };
        call.may_wait(call.sender)?;
        let biomes = Arc::clone(&call.context()?.biomes);
        let shares = Arc::<BiomeShares>::default();
        let count = BiomeCount::operation(Arc::clone(&region.shape), Arc::clone(&shares));
        let edit = call.unmasked_edit(region, count);
        let outside = edit.outside;
        let tell = Tell::new(move |summary| {
            let Some(shares) = shares.get() else {
                return finished(summary, outside, true);
            };
            let all: u64 = shares.iter().map(|(_, count)| count).sum();
            let title = Message::new("biome.biomeinfo.title").arg(grouped(all));
            let mut lines = vec![title.heading()];
            lines.extend(shares.iter().map(|&(biome, count)| {
                Message::new("biome.biomeinfo.share")
                    .arg(percent(count, all))
                    .arg(biomes.name(biome).unwrap_or_default())
                    .arg(grouped(count))
            }));
            lines.extend(missing(summary));
            lines
        });
        Ok(Outcome::Edit(NewEdit {
            recording: None,
            generate: false,
            tell: Some(tell),
            ..edit
        }))
    })
.text("biome.biomeinfo")
.takes(Input::PARAMS);

/// A share with two digits behind the point.
fn percent(part: u64, all: u64) -> Message {
    let hundredths = u128::from(part) * 10_000 / u128::from(all.max(1));
    let hundredths = u32::try_from(hundredths).unwrap_or(u32::MAX);
    Message::decimal(f64::from(hundredths) / 100.0, 2)
}
