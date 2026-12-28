//! `//regen`: generates the region anew.

use std::sync::{Arc, OnceLock};

use souledit_core::clipboard::{Clipboard, HeldClipboard, Regenerate};
use souledit_core::engine::Updates;
use souledit_core::op::Unsettled;
use soulkit::arguments;
use soulkit::command::{Caller, Fault, Kind, Offers, Optional, Switch};
use soulkit::message::{Message, Tone};

use crate::clipboard::pasting::{Parts, paste};
use crate::clipboard::{into_clipboard, next_clipboard, refused};
use crate::deletion::spread;
use crate::edit::{finished, grouped};
use crate::limits::Limit;
use crate::terrain::{terrain, why};
use crate::{Command, NewEdit, Outcome, SoulEdit, Tell};

/// The seed of a world: a number, or a text that stands for one as in the game.
#[derive(Clone, Copy, Debug)]
struct Seed;

impl Kind<SoulEdit> for Seed {
    type Value = i64;

    fn parse(&self, text: &str, _: &dyn Caller<SoulEdit>) -> Result<i64, Fault> {
        Ok(text.parse().unwrap_or_else(|_| {
            let units = text.encode_utf16().map(i32::from);
            let number = units.fold(0_i32, |sum, unit| sum.wrapping_mul(31).wrapping_add(unit));
            number.into()
        }))
    }

    fn suggest(&self, _: &dyn Caller<SoulEdit>, _: &mut Offers<'_>) {}

    fn explain(&self) -> Message {
        Message::new("region.regen.kind")
    }
}

arguments! {
    struct Input for SoulEdit {
        seed: Option<i64> = Optional(Seed),
        biomes: bool = Switch('b'),
        copy: bool = Switch('c'),
    }
}

pub const COMMAND: Command = Command::with(&["/regen"], "souledit.region.regen", |given, call| {
    let region = call.region()?;
    let input = Input::read(given)?;
    let limits = call.limits();
    let bounds = region.shape.bounds();
    let (chunks, most) = (spread(bounds), limits.get(Limit::RegenChunks));
    if chunks > most {
        let what = Message::new("region.regen.too-large");
        return Err(what.arg(grouped(chunks)).arg(grouped(most)).into());
    }
    let terrain = terrain(call, &region.world)?;
    call.may_wait(call.sender)?;
    let trouble = Arc::<OnceLock<_>>::default();
    let order = Regenerate {
        clipboard: if input.copy {
            next_clipboard(call, bounds)?
        } else {
            Arc::new(Clipboard::new(bounds, bounds.min()))
        },
        shape: Arc::clone(&region.shape),
        terrain,
        seed: input.seed,
        side: call.settings.chunks.regen_side,
        biomes: input.biomes,
        entities: input.copy.then(|| limits.get(Limit::Entities)),
        room: if input.copy {
            call.state.room_for_clipboard(&call.session)
        } else {
            call.state.room_for_copies()
        },
        max_block_entities: limits.get(Limit::BlockEntities),
        then: None,
        unsettled: None,
        trouble: Arc::clone(&trouble),
    };
    let blocks = Arc::clone(&order.clipboard);
    let problem = move || trouble.get().map(|trouble| why(trouble, &limits));
    if input.copy {
        let edit = NewEdit {
            recording: None,
            generate: false,
            ..call.unmasked_edit(region, order.into_operation())
        };
        return Ok(into_clipboard(call, edit, (blocks, false), problem));
    }
    let held = HeldClipboard::new(Arc::clone(&blocks));
    let parts = Parts {
        air: true,
        void: true,
        mask: None,
        biomes: input.biomes,
        entities: false,
    };
    let place = (bounds.min(), region.world.clone());
    let (_, paste, _) = paste(call, &held, place, parts, call.context()?)?;
    let unsettled = Arc::<Unsettled>::default();
    let order = Regenerate {
        then: Some(paste),
        unsettled: Some(Arc::clone(&unsettled)),
        ..order
    };
    let mut edit = call.new_edit(region, order.into_operation())?;
    // If the blocks around edits react anyway, these do too.
    edit.updates.get_or_insert(Updates::Unsettled(unsettled));
    let (outside, is_recorded) = (edit.outside, edit.recording.is_some());
    edit.tell = Some(Tell::new(move |summary| {
        let missing = || blocks.content().err();
        let problem = problem().or_else(|| refused(missing()?, &limits));
        if let Some(problem) = problem {
            return vec![Message::new("region.refused").arg(problem).tone(Tone::Error)];
        }
        finished(summary, outside, is_recorded)
    }));
    Ok(Outcome::Edit(edit))
})
.text("region.regen")
.takes(Input::PARAMS);
