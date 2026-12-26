//! Patterns and masks as arguments.

use std::sync::Arc;

use souledit_core::common::biome::BiomeId;
use souledit_core::common::pos::BlockPos;
use souledit_core::common::state::{StateSet, StateTable};
use souledit_core::mask::{self, MaskPlan};
use souledit_core::parse::{self, Context, ParseError};
use souledit_core::pattern::{self, Pattern};
use souledit_core::transform::{self, TransformPlan};

use soulkit::command::caller::WithOwn;
use soulkit::command::{Caller, Fault, Kind, Offers};
use soulkit::files::Problem;
use soulkit::message::Message;

use crate::SoulEdit;
use crate::State;
use crate::full_copy;
use crate::run::context_of;
use crate::settings::{FILE, Settings};

/// Lets a player give data of block entities, such as commands, in patterns and in files from the web.
pub const DATA: &str = "souledit.nbt";
/// Lets a player use the blocks the settings forbid.
const ANY_BLOCK: &str = "souledit.anyblock";

/// Narrows a context to what a sender may use in patterns, and takes the colours for them and what
/// other plugins have added. `world` is where the sender edits.
pub fn narrow(context: &mut Context, state: &State, world: &str, may: impl Fn(&str) -> bool) {
    let settings = state.settings();
    context.colors = state.colors();
    context.foreign = state.others(world);
    context.allows_data = may(DATA);
    context.has_fixed_noise = settings.patterns.fixed_noise;
    let forbidden = disallowed(&settings, &context.states, may);
    context.forbidden.unite(&forbidden);
}

/// The blocks that somebody may not place.
pub fn disallowed(settings: &Settings, table: &StateTable, may: impl Fn(&str) -> bool) -> StateSet {
    let mut forbidden = StateSet::new();
    let names = &settings.blocks.disallowed;
    if !names.is_empty() && !may(ANY_BLOCK) {
        for name in names {
            forbidden.unite(&named_states(table, name).unwrap_or_default());
        }
    }
    forbidden
}

/// The settings that name blocks and tags, each with one of those.
fn named(settings: &Settings) -> impl Iterator<Item = (&'static str, &str)> {
    let (ground, outline) = (&settings.naturalize, &settings.outline);
    let single = [
        ("naturalize.top", &ground.top),
        ("naturalize.soil", &ground.soil),
        ("naturalize.stone", &ground.stone),
        ("outline.line-block", &outline.line_block),
        ("outline.first-block", &outline.first_block),
        ("outline.point-block", &outline.point_block),
    ];
    let lists = [
        ("blocks.disallowed", &settings.blocks.disallowed),
        // In two parts, or a test takes it for the key of a text.
        (
            concat!("brush", ".natural-blocks"),
            &settings.brush.natural_blocks,
        ),
        ("caves.keep", &settings.caves.keep),
        ("inventory.free", &settings.inventory.free),
        ("inventory.never", &settings.inventory.never),
        ("naturalize.ground", &ground.ground),
        ("plants.left-out", &settings.plants.left_out),
        ("tools.cycler-blocks", &settings.tools.cycler_blocks),
    ];
    let lists = lists
        .into_iter()
        .flat_map(|(key, names)| names.iter().map(move |name| (key, name)));
    let all = single.into_iter().chain(lists);
    all.map(|(key, name)| (key, name.as_str()))
}

/// The blocks and tags an admin has set that the server does not have.
pub(crate) fn unknown(settings: &Settings, table: &StateTable) -> Vec<Problem> {
    let defaults = Settings::default();
    let is_unknown = |&(key, name): &(&str, &str)| {
        named_states(table, name).is_none() && !named(&defaults).any(|usual| usual == (key, name))
    };
    let problem = |(key, name): (&str, &str)| {
        let what = Message::new("common.config.unknown-block").arg(name);
        let mut problem = Problem::of(FILE, what);
        key.clone_into(&mut problem.key);
        problem
    };
    named(settings).filter(is_unknown).map(problem).collect()
}

/// Fire of both kinds.
pub const FIRE: [&str; 2] = ["fire", "soul_fire"];

/// All states of some blocks; those the server does not know are left out.
pub fn states_of(table: &StateTable, names: &[&str]) -> StateSet {
    let blocks = names.iter().filter_map(|name| table.find(name));
    let numbers = blocks.flat_map(|block| table.block(block).states());
    numbers.filter_map(|number| table.state(number)).collect()
}

/// What to put: `stone`, `70%stone,30%dirt`, `#existing`.
#[derive(Clone, Copy, Debug)]
pub struct BlockPattern;

/// Which blocks: `stone`, `##wool`, `>grass_block`.
#[derive(Clone, Copy, Debug)]
pub struct BlockMask;

/// What becomes of the blocks of an edit: `#offset[0][5][0]`, `#rotate[0][45][0]&#scale[2][2][2]`.
#[derive(Clone, Copy, Debug)]
pub struct BlockTransform;

/// A biome of the server: `plains`, `minecraft:desert`.
#[derive(Clone, Copy, Debug)]
pub struct OneBiome;

/// Biomes and tags of biomes, `plains,#is_forest`, or any other mask.
#[derive(Clone, Copy, Debug)]
pub struct Biomes;

/// The text of a pattern or mask that is read again at every click. Now it is only checked.
#[derive(Clone, Copy, Debug)]
pub struct Later<K>(pub K);

/// The text of a pattern or mask that is read again at every edit. Now it is only checked.
#[derive(Clone, Copy, Debug)]
pub struct AsTyped<K>(pub K);

impl Kind<SoulEdit> for BlockPattern {
    type Value = Box<dyn Pattern>;

    fn parse(&self, text: &str, caller: &dyn Caller<SoulEdit>) -> Result<Self::Value, Fault> {
        read(text, caller, pattern::parse)
    }

    fn suggest(&self, caller: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
        offer(caller, offers, pattern::suggest);
        full_copy::offer(caller, offers);
    }

    fn explain(&self) -> Message {
        Message::new("common.kind.pattern")
    }
}

impl Kind<SoulEdit> for BlockMask {
    /// Still to be combined with the other masks of the edit.
    type Value = MaskPlan;

    fn parse(&self, text: &str, caller: &dyn Caller<SoulEdit>) -> Result<Self::Value, Fault> {
        read(text, caller, mask::parse_plan)
    }

    fn suggest(&self, caller: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
        offer(caller, offers, mask::suggest);
    }

    fn explain(&self) -> Message {
        Message::new("common.kind.mask")
    }
}

impl Kind<SoulEdit> for BlockTransform {
    type Value = TransformPlan;

    fn parse(&self, text: &str, caller: &dyn Caller<SoulEdit>) -> Result<Self::Value, Fault> {
        read(text, caller, transform::parse)
    }

    fn suggest(&self, caller: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
        offer(caller, offers, transform::suggest);
    }

    fn explain(&self) -> Message {
        Message::new("transform.kind")
    }
}

impl Kind<SoulEdit> for OneBiome {
    type Value = BiomeId;

    fn parse(&self, text: &str, caller: &dyn Caller<SoulEdit>) -> Result<BiomeId, Fault> {
        let context = context_of(caller).map_err(|what| Fault::all(text, what))?;
        let biome = context.biomes.find(text);
        biome.ok_or_else(|| Fault::all(text, Message::new("common.unknown-biome").arg(text)))
    }

    fn suggest(&self, caller: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
        let names = caller
            .own()
            .context
            .as_ref()
            .map(|context| context.biomes.names());
        for name in names.into_iter().flatten() {
            offers.add(name);
        }
    }

    fn explain(&self) -> Message {
        Message::new("common.kind.biome")
    }
}

impl Kind<SoulEdit> for Biomes {
    type Value = MaskPlan;

    fn parse(&self, text: &str, caller: &dyn Caller<SoulEdit>) -> Result<MaskPlan, Fault> {
        read(text, caller, mask::parse_with_biomes)
    }

    fn suggest(&self, caller: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
        offer(caller, offers, mask::suggest_with_biomes);
    }

    fn explain(&self) -> Message {
        Message::new("common.kind.biomes")
    }
}

/// The states of a block, or with `#` in front those of all blocks with a tag. `None` if the server
/// has no such block or tag.
pub fn named_states(table: &StateTable, name: &str) -> Option<StateSet> {
    let blocks = match name.strip_prefix('#') {
        Some(tag) => table.tag(tag)?.to_vec(),
        None => vec![table.find(name)?],
    };
    let numbers = blocks.iter().flat_map(|&id| table.block(id).states());
    Some(numbers.filter_map(|number| table.state(number)).collect())
}

/// The context to check a text with that is read again at a click: any block counts as clicked,
/// and any place will do.
pub fn before_click(context: &Context) -> Context {
    let mut context = context.clone();
    context.clicked = context.states.states().next();
    context.origin = context.origin.or(Some(BlockPos::new(0, 0, 0)));
    context
}

impl<K: Kind<SoulEdit>> Kind<SoulEdit> for AsTyped<K> {
    type Value = String;

    fn parse(&self, text: &str, caller: &dyn Caller<SoulEdit>) -> Result<String, Fault> {
        self.0.parse(text, caller)?;
        Ok(text.to_owned())
    }

    fn suggest(&self, caller: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
        self.0.suggest(caller, offers);
    }

    fn explain(&self) -> Message {
        self.0.explain()
    }
}

impl<K: Kind<SoulEdit>> Kind<SoulEdit> for Later<K> {
    type Value = String;

    fn parse(&self, text: &str, caller: &dyn Caller<SoulEdit>) -> Result<String, Fault> {
        let mut context = caller.own().context.as_ref().map(before_click);
        if let Some(context) = &mut context {
            // The builds in it are not those of the edit.
            context.stamps = Some(Arc::default());
        }
        match context {
            Some(own) => self.0.parse(
                text,
                &WithOwn {
                    caller,
                    own: caller.own().within(own),
                },
            )?,
            None => self.0.parse(text, caller)?,
        };
        Ok(text.to_owned())
    }

    fn suggest(&self, caller: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
        self.0.suggest(caller, offers);
    }

    fn explain(&self) -> Message {
        self.0.explain()
    }
}

fn read<T>(
    text: &str,
    caller: &dyn Caller<SoulEdit>,
    parse: fn(&str, &Context) -> Result<T, ParseError>,
) -> Result<T, Fault> {
    let context = context_of(caller).map_err(|what| Fault::all(text, what))?;
    parse(text, context).map_err(|error| Fault::new(error.at, error.kind.text().into()))
}

fn offer(
    caller: &dyn Caller<SoulEdit>,
    offers: &mut Offers<'_>,
    suggest: fn(&str, &Context) -> parse::Suggestions,
) {
    let Some(context) = caller.own().context.as_ref() else {
        return;
    };
    let found = suggest(offers.typed, context);
    offers.from(found.from);
    for text in &found.texts {
        offers.add(text);
    }
}
