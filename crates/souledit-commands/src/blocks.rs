//! Patterns and masks as arguments.

use souledit_core::common::biome::BiomeId;
use souledit_core::mask::{self, MaskPlan};
use souledit_core::parse::{self, Context, ParseError};
use souledit_core::pattern::{self, Pattern};

use crate::common::caller::{Caller, InContext};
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

/// A biome of the server: `plains`, `minecraft:desert`.
#[derive(Clone, Copy, Debug)]
pub struct OneBiome;

/// The text of a pattern or mask that is read again at every click. Now it is only checked.
#[derive(Clone, Copy, Debug)]
pub struct Later<K>(pub K);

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

impl Kind for OneBiome {
    type Value = BiomeId;

    fn parse(&self, text: &str, caller: &dyn Caller) -> Result<BiomeId, Fault> {
        let Some(context) = caller.context() else {
            return Err(Fault::all(text, Message::new("common.starting")));
        };
        let biome = context.biomes.find(text);
        biome.ok_or_else(|| Fault::all(text, Message::new("common.unknown-biome").arg(text)))
    }

    fn suggest(&self, caller: &dyn Caller, offers: &mut Offers<'_>) {
        let names = caller.context().map(|context| context.biomes.names());
        for name in names.into_iter().flatten() {
            offers.add(name);
        }
    }

    fn explain(&self) -> Message {
        Message::new("common.kind.biome")
    }
}

/// The context to check a text with that is read again at a click: any block counts as clicked.
pub fn before_click(context: &Context) -> Context {
    let mut context = context.clone();
    context.clicked = context.states.states().next();
    context
}

impl<K: Kind> Kind for Later<K> {
    type Value = String;

    fn parse(&self, text: &str, caller: &dyn Caller) -> Result<String, Fault> {
        let context = caller.context().map(before_click);
        match context {
            Some(context) => self.0.parse(text, &InContext { caller, context })?,
            None => self.0.parse(text, caller)?,
        };
        Ok(text.to_owned())
    }

    fn suggest(&self, caller: &dyn Caller, offers: &mut Offers<'_>) {
        self.0.suggest(caller, offers);
    }

    fn explain(&self) -> Message {
        self.0.explain()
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
    parse(text, context).map_err(|error| Fault::new(error.at, error.kind.text().into()))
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
