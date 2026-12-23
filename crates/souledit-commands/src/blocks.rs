//! Patterns and masks as arguments.

use souledit_core::mask::{self, MaskPlan};
use souledit_core::parse::{self, Context, ParseError};
use souledit_core::pattern::{self, Pattern};

use crate::common::caller::Caller;
use crate::common::fault::Fault;
use crate::common::kind::Kind;
use crate::common::message::Message;
use crate::common::suggest::Offers;

/// What to put: `stone`, `70%stone,30%dirt`, `#existing`.
#[derive(Clone, Copy, Debug)]
pub struct BlockPattern;

/// Which blocks: `stone`, `##wool`, `>grass_block`.
#[derive(Clone, Copy, Debug)]
pub struct BlockMask;

impl Kind for BlockPattern {
    type Value = Box<dyn Pattern>;

    fn parse(&self, text: &str, caller: &dyn Caller) -> Result<Self::Value, Fault> {
        read(text, caller, pattern::parse)
    }

    fn suggest(&self, caller: &dyn Caller, offers: &mut Offers<'_>) {
        offer(caller, offers, pattern::suggest);
    }

    fn explain(&self) -> Message {
        Message::new("common.kind.pattern")
    }
}

impl Kind for BlockMask {
    /// Still to be combined with the other masks of the edit.
    type Value = MaskPlan;

    fn parse(&self, text: &str, caller: &dyn Caller) -> Result<Self::Value, Fault> {
        read(text, caller, mask::parse_plan)
    }

    fn suggest(&self, caller: &dyn Caller, offers: &mut Offers<'_>) {
        offer(caller, offers, mask::suggest);
    }

    fn explain(&self) -> Message {
        Message::new("common.kind.mask")
    }
}

fn read<T>(
    text: &str,
    caller: &dyn Caller,
    parse: fn(&str, &Context) -> Result<T, ParseError>,
) -> Result<T, Fault> {
    let Some(context) = caller.context() else {
        return Err(Fault::all(text, Message::new("common.starting")));
    };
    parse(text, context).map_err(|error| {
        let text = error.kind.text();
        let what = text
            .args
            .into_iter()
            .fold(Message::new(text.key), Message::arg);
        Fault::new(error.at, what)
    })
}

fn offer(
    caller: &dyn Caller,
    offers: &mut Offers<'_>,
    suggest: fn(&str, &Context) -> parse::Suggestions,
) {
    let Some(context) = caller.context() else {
        return;
    };
    let found = suggest(offers.typed, context);
    offers.from(found.from);
    for text in &found.texts {
        offers.add(text);
    }
}
