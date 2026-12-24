//! Edits of connected blocks near the place where the sender builds.

use std::sync::{Arc, OnceLock};

use souledit_core::common::pos::{BlockBox, BlockPos};
use souledit_core::common::shape::{Ellipsoid, Shape};
use souledit_core::common::state::{Direction, StateSet};
use souledit_core::engine::End;
use souledit_core::mask::MaskPlan;
use souledit_core::op::{Fill, Flood, Operation, Reached, Steps, Through};
use souledit_core::pattern::{Pattern, Single};
use soulkit::message::{Message, Tone};

use super::nearby::Place;
use crate::blocks::states_of;
use crate::edit::{self, Cut, grouped};
use crate::limits::{Limit, UNLIMITED};
use crate::{Answer, NewEdit, Outcome, Tell};

/// The blocks of water. A bubble column is water that moves up or down.
pub const WATER: [&str; 2] = ["water", "bubble_column"];

/// A search for connected blocks and what to do with them.
pub struct Connected {
    /// Where it starts; only blocks it may enter count.
    pub start: Arc<dyn Shape>,
    /// What it never leaves, and the edit neither.
    pub within: Arc<dyn Shape>,
    /// The blocks it goes through.
    pub through: MaskPlan,
    /// The steps it takes.
    pub steps: Steps,
    /// After that it goes on from all it has reached this way through these blocks.
    pub further: Option<(Steps, MaskPlan)>,
    /// Which of the blocks it has reached change; all without one.
    pub mask: Option<MaskPlan>,
    /// What they become.
    pub pattern: Box<dyn Pattern>,
    /// What is told when there is nothing to start from.
    pub nothing: &'static str,
}

impl Connected {
    /// Orders the edit. The volume that counts for the limits is what the search reaches.
    pub fn edit(self, place: &Place<'_>) -> Answer {
        let call = place.call;
        let (table, shared) = (&place.context.states, &place.context.shared);
        let region = call.inside(place.world.clone(), self.within)?;
        call.may_wait(call.sender)?;

        let most = call.limits().get(Limit::Volume);
        let flood = |start, steps, through: MaskPlan| Flood {
            start,
            within: Arc::clone(&region.shape),
            through: Through::Matching(through.into_mask(table)),
            steps,
            limit: most,
            holds_others: true,
            shared: Arc::clone(shared),
        };
        let first = flood(self.start, self.steps, self.through);
        // Its start is only known then.
        let nowhere = Arc::clone(&region.shape);
        let further = self
            .further
            .map(|(steps, through)| flood(nowhere, steps, through));
        let mask = self.mask.map(|mask| mask.into_mask(table));
        let (pattern, shared) = (self.pattern, Arc::clone(shared));

        // Whether the search has found something, and whether it stopped at the limit.
        let found = Arc::new(OnceLock::new());
        let end = {
            let found = Arc::clone(&found);
            move |reached: Reached, was_cut: bool| {
                let blocks = reached.blocks?;
                // Set once: only the last search ends here, and only once.
                let _ = found.set(was_cut || reached.is_cut);
                let fill = Fill {
                    shape: Arc::new(blocks),
                    mask,
                    pattern,
                    shared,
                };
                Some(Operation::Block(Box::new(fill)))
            }
        };
        let operation = first.then(move |reached| {
            let Some(further) = further else {
                return end(reached, false);
            };
            let was_cut = reached.is_cut;
            let start = Arc::new(reached.blocks?);
            let further = Flood { start, ..further };
            Some(further.then(move |reached| end(reached, was_cut)))
        });

        let new = call.new_edit(region, operation)?;
        let (is_recorded, nothing) = (new.recording.is_some(), self.nothing);
        let tell = Tell::new(move |summary| {
            let is_cut = found.get();
            if summary.end == End::Done && is_cut.is_none() {
                let nothing = Message::new(nothing).tone(Tone::Error);
                return [nothing]
                    .into_iter()
                    .chain(edit::missing(summary))
                    .collect();
            }
            let mut lines = edit::finished(summary, false, is_recorded);
            if is_cut == Some(&true) && most != UNLIMITED {
                let cut = Message::new("utility.cut").arg(grouped(most));
                lines.push(cut.tone(Tone::Error));
            }
            lines
        });
        // Where the world ends the search ends like at a wall: nothing is missing.
        Ok(Outcome::Edit(NewEdit {
            outside: false,
            tell: Some(tell),
            ..new
        }))
    }
}

/// `//fixwater` and `//fixlava`: makes a source of every block of a fluid that is connected to the
/// place, at its height and below.
pub fn fix(place: &Place<'_>, radius: f64, fluid: &[&str], nothing: &'static str) -> Answer {
    place.call.check_radius(radius)?;
    let table = &place.context.states;
    let source = fluid.first().and_then(|name| table.find(name));
    let source = source.ok_or_else(|| Message::new("common.starting"))?;
    let ball = Ellipsoid::new(place.at, [radius; 3]);
    let (min, max) = (ball.bounds().min(), ball.bounds().max());
    let below = Cut {
        shape: Arc::new(ball),
        bounds: BlockBox::new(
            min,
            BlockPos {
                y: place.at.y,
                ..max
            },
        ),
    };
    let flowing = table.block(source).states();
    let flowing: StateSet = flowing.filter_map(|number| table.state(number)).collect();
    Connected {
        start: Arc::new(around(place)),
        within: Arc::new(below),
        through: MaskPlan::states(states_of(table, fluid)),
        steps: Steps::Sides(&Direction::ALL),
        further: None,
        mask: Some(MaskPlan::states(flowing)),
        pattern: Box::new(Single(table.block(source).default_state())),
        nothing,
    }
    .edit(place)
}

/// The place and the blocks around it.
pub fn around(place: &Place<'_>) -> BlockBox {
    BlockBox::new(place.at, place.at).grown(1)
}
