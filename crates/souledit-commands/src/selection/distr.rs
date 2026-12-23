//! `//distr`: tells which blocks the selection or the clipboard is made of.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::sync::Arc;

use souledit_core::clipboard::ClipboardSurvey;
use souledit_core::common::pos::{BlockBox, BlockPos};
use souledit_core::common::state::{Block, StateId, StateTable};
use souledit_core::mask::MaskPlan;
use souledit_core::op::StateCounts;
use soulkit::arguments;
use soulkit::command::kind::PAGE;
use soulkit::command::page::page;
use soulkit::command::{Fault, Setting, Switch};
use soulkit::message::{Message, Tone};

use super::reading::{order, percent, survey};
use crate::blocks::BlockMask;
use crate::clipboard::held;
use crate::edit::{Region, grouped};
use crate::{Answer, Call, Command, Outcome, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        clipboard: bool = Switch('c'),
        states: bool = Switch('d'),
        mask: Option<MaskPlan> = Setting('m', BlockMask),
        page: Option<usize> = Setting('p', PAGE),
    }
}

pub const COMMAND: Command = Command::with(&["/distr"], "souledit.selection.distr", |given, call| {
        let input = Input::read(given)?;
        if input.page.is_some() {
            let last = call.session.with(|session| session.distribution.clone());
            let last = last.ok_or_else(|| Message::new("selection.distr.nothing"))?;
            return Ok(Outcome::Reply(last.shown(input.page, &call.command.typed())?));
        }
        count(call, input)
    })
.text("selection.distr")
.takes(Input::PARAMS);

/// Blocks by their kind or state.
#[derive(Debug)]
pub struct Distribution {
    table: Arc<StateTable>,
    /// Whether the states of a block are told apart.
    by_state: bool,
    all: u64,
    /// The most frequent ones first, then by name. A kind is there with one of its states.
    counts: Vec<(StateId, u64)>,
}

impl Distribution {
    fn new(table: Arc<StateTable>, by_state: bool, found: &StateCounts) -> Self {
        let mut counts: Vec<_> = if by_state {
            found.iter().collect()
        } else {
            let mut kinds = BTreeMap::new();
            for (state, count) in found.iter() {
                let kind = table.block_of(state).map(Block::default_state);
                *kinds.entry(kind.unwrap_or(state)).or_insert(0) += count;
            }
            kinds.into_iter().collect()
        };
        let mut distribution = Self {
            table,
            by_state,
            all: counts.iter().map(|&(_, count)| count).sum(),
            counts: Vec::new(),
        };
        counts.sort_by_cached_key(|&(state, count)| (Reverse(count), distribution.name(state)));
        distribution.counts = counts;
        distribution
    }

    fn name(&self, state: StateId) -> String {
        match self.table.block_of(state) {
            Some(block) if !self.by_state => block.name().to_owned(),
            _ => self.table.text(state).to_string(),
        }
    }

    /// A page of it; `command` shows others.
    fn shown(&self, number: Option<usize>, command: &str) -> Result<Vec<Message>, Fault> {
        let title = Message::new("selection.distr.title").arg(grouped(self.all));
        page(title, &self.counts, number, command, |&(state, count)| {
            Message::new("selection.distr.line")
                .arg(Message::from(percent(count, self.all)).tone(Tone::Value))
                .arg(self.name(state))
                .arg(grouped(count))
        })
    }
}

/// Orders the count. Its result is there for `-p` until the next one.
fn count(call: &Call<'_>, input: Input) -> Answer {
    let context = call.context()?;
    let (table, slot) = (Arc::clone(&context.states), Arc::clone(&call.session));
    let keep = move |found: &StateCounts| {
        let distribution = Arc::new(Distribution::new(table, input.states, found));
        slot.change(|session| session.distribution = Some(Arc::clone(&distribution)));
        distribution
    };
    let command = call.command.typed();
    let first_page = move |distribution: &Distribution| {
        let lines = distribution.shown(None, &command);
        lines.unwrap_or_else(|fault| vec![fault.what])
    };
    let look = StateCounts::default();
    if !input.clipboard {
        let region = call.region()?;
        let survey = survey(call, &region, input.mask, look)?;
        return order(
            call,
            region,
            |put| survey.then(move |found, _| put(keep(&found))),
            move |distribution| first_page(distribution),
        );
    }
    let survey = ClipboardSurvey {
        clipboard: held(call)?.clipboard,
        mask: input.mask.map(|mask| mask.into_mask(&context.states)),
        look,
        shared: Arc::clone(&context.shared),
    };
    // Any place: nothing of the world is read.
    let origin = BlockPos::new(0, 0, 0);
    let region = Region {
        world: call.world()?,
        shape: Arc::new(BlockBox::new(origin, origin)),
        outside: false,
    };
    order(
        call,
        region,
        |put| survey.then(move |found| put(found.map(|found| keep(&found)))),
        move |distribution| match distribution {
            Ok(distribution) => first_page(distribution),
            Err(_) => vec![Message::new("selection.distr.unfinished").tone(Tone::Error)],
        },
    )
}
