//! The example of SoulEdit: a plugin that fills an arena and brings it back, through the crate
//! `souledit-api`. It runs without SoulEdit as well, and says so when it is asked for something.
//!
//! `/arena <deed> [text] [field=value]…` does one thing at a time, from the console too, and tells
//! what came of it. `scripts/interface.py` tries SoulEdit that way.
//!
//! | Deed | What it does |
//! |---|---|
//! | `fill <pattern>` | fills the arena; the fields are those of [`Edit`]: `mask=air player=Kim limit=9` |
//! | `undo`, `redo` | takes the last edit back, repeats it |
//! | `again` | gives the last edit once more, as if the answer had got lost |
//! | `state`, `cancel` | says how far the last order is, ends it |
//! | `check <pattern>` | says whether a pattern can be read |
//! | `select <player>` | tells what a player has selected and selects the arena for them |
//! | `chosen <player>` | the same for all kinds of selections, without setting one |
//! | `choose <player> <kind>` | selects something of this kind for them, or `nothing` |
//! | `cost <pattern>` | how long the call for an edit takes |
//! | `copy`, `load`, `save`, `paste <name>` | copies the arena into a clipboard, loads one, saves it, pastes it: `file=own:house at=0,90,0 turn=45` |
//! | `make`, `put`, `read <name>` | puts a clipboard together by the section, counts its blocks |
//! | `give`, `take <name>` | hands a clipboard to `player=Kim`, takes over theirs |
//! | `list`, `forget <name>` | tells of all clipboards, lets go of one |
//! | `blocks <block>` | fills `section=0,5,0` with a block |
//! | `pages` | changes values on all pages for a panel and puts them back; the log says what is wrong. Only natively |
//!
//! It also adds patterns, masks and brushes to those of SoulEdit, such as
//! `//set #checker[stone][dirt]` and `/brush tower stone`: see `patterns` and `brushes`.

#![deny(unsafe_code)]

mod brushes;
mod clipboards;
mod patterns;
mod selections;

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Instant;

use souledit_api::extension::Extension;
use souledit_api::{
    Axis, CANCEL, CHECK, Done, EDITS, Edit, Fault, GET, Outcome, SOULEDIT, Shape, Text, TextKind,
    Which, Whose, redo, select, selection, undo,
};
use soulkit::arguments;
use soulkit::command::kind::{Choice, Word, Words};
use soulkit::command::{App, Command, Commands, Optional, Required};
use soulkit::message::Message;
use soulkit_api::panel::testing::Trial;
use soulkit_server::sdk::{self, BlockPos, Ctx, info, prelude::*};
use soulkit_server::{Act, Kit, act};

/// Where the arena is.
const OVERWORLD: &str = "minecraft:overworld";
/// The corners of the arena.
const ARENA: [BlockPos; 2] = [
    BlockPos { x: 0, y: 70, z: 0 },
    BlockPos {
        x: 15,
        y: 79,
        z: 15,
    },
];

/// What the last edit was, and the last order: the edit itself, or taking it back.
static LAST: Mutex<Option<(Edit, Uuid)>> = Mutex::new(None);

/// Remembers an order that is no edit, for `state` and `cancel`.
fn order(id: Uuid) {
    if let Some((_, order)) = last().as_mut() {
        *order = id;
    }
}

fn last() -> MutexGuard<'static, Option<(Edit, Uuid)>> {
    LAST.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the library has to know about the plugin.
#[derive(Debug)]
struct Arena;

impl App for Arena {
    type Own = ();
    type Effect = Act;
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Deed {
    Fill,
    Undo,
    Redo,
    Again,
    State,
    Cancel,
    Check,
    Select,
    Chosen,
    Choose,
    Cost,
    Load,
    Save,
    Copy,
    Paste,
    Make,
    Put,
    Read,
    Give,
    Take,
    List,
    Forget,
    Blocks,
    Pages,
}

const DEEDS: Choice<Deed> = Choice(&[
    (&["fill"], Deed::Fill),
    (&["undo"], Deed::Undo),
    (&["redo"], Deed::Redo),
    (&["again"], Deed::Again),
    (&["state"], Deed::State),
    (&["cancel"], Deed::Cancel),
    (&["check"], Deed::Check),
    (&["select"], Deed::Select),
    (&["chosen"], Deed::Chosen),
    (&["choose"], Deed::Choose),
    (&["cost"], Deed::Cost),
    (&["load"], Deed::Load),
    (&["save"], Deed::Save),
    (&["copy"], Deed::Copy),
    (&["paste"], Deed::Paste),
    (&["make"], Deed::Make),
    (&["put"], Deed::Put),
    (&["read"], Deed::Read),
    (&["give"], Deed::Give),
    (&["take"], Deed::Take),
    (&["list"], Deed::List),
    (&["forget"], Deed::Forget),
    (&["blocks"], Deed::Blocks),
    (&["pages"], Deed::Pages),
]);

arguments! {
    struct Input for Arena {
        deed: Deed = Required(DEEDS),
        text: Option<String> = Optional(Word),
        fields: Option<String> = Optional(Words),
    }
}

const COMMANDS: Commands<Arena> = &[&[&Command::new(&["arena"], "arena.use", |given, _| {
    let Input { deed, text, fields } = Input::read(given)?;
    let (text, fields) = (text.unwrap_or_default(), fields.unwrap_or_default());
    Ok(act(move |here| {
        let Some(ctx) = here.ctx() else {
            return Ok(Vec::new());
        };
        let said = match run(ctx, deed, &text, &fields) {
            Ok(said) => said,
            Err(Fault::Missing(why)) => format!("no SoulEdit: {why}"),
            Err(Fault::Refused(no)) => {
                format!("SoulEdit refuses, {}: {}", no.reason.word(), no.text)
            }
            Err(fault) => format!("failed: {fault}"),
        };
        Ok(vec![Message::text(format!("arena {deed:?}: {said}"))])
    }))
})
.text("")
.takes(Input::PARAMS)]];

fn run(ctx: &Ctx<'_>, deed: Deed, text: &str, fields: &str) -> Result<String, Fault> {
    let given = || {
        let last = last().clone();
        last.ok_or_else(|| Fault::from(Error::msg("there was no order")))
    };
    match deed {
        Deed::Fill => {
            let edit = with_fields(Edit::set(arena(ARENA), text), fields)?;
            fill(ctx, edit)
        }
        Deed::Again => fill(ctx, given()?.0),
        Deed::Undo | Deed::Redo => {
            let (edit, _) = given()?;
            let order = if deed == Deed::Undo {
                undo(ctx, edit.id, tell)
            } else {
                redo(ctx, edit.id, tell)
            }?;
            *last() = Some((edit, order));
            Ok(format!("taken as {}", short(order)))
        }
        Deed::State | Deed::Cancel => {
            let function = if deed == Deed::State { &GET } else { &CANCEL };
            let id = given()?.1;
            let now = SOULEDIT.call(ctx, function, Which { id })?;
            let end = now.end.map_or(String::new(), |done| told(&done));
            Ok(format!("{}, {} blocks{end}", now.state.word(), now.changed))
        }
        Deed::Check => {
            let (kind, text) = (TextKind::Pattern, text.to_owned());
            SOULEDIT.call(ctx, &CHECK, Text { kind, text })?;
            Ok("it can be read".to_owned())
        }
        Deed::Select => {
            let player = Player::find(text)?.uuid();
            let before = selection(player)?;
            let before = before.map_or("nothing".to_owned(), |area| area.to_string());
            let is_done = select(ctx, player, Some(&arena(ARENA)))?;
            Ok(format!("{before} before, done: {is_done}"))
        }
        Deed::Chosen => selections::tell(ctx, text),
        Deed::Choose => selections::choose(ctx, text, fields),
        Deed::Cost => cost(ctx, text),
        Deed::Pages => pages(),
        _ => clipboards::run(ctx, deed, text, fields),
    }
}

fn arena(corners: [BlockPos; 2]) -> Shape {
    let world = OVERWORLD.to_owned();
    Shape::Cuboid { world, corners }
}

/// Orders an edit. Its end comes later, however long it takes.
fn fill(ctx: &Ctx<'_>, edit: Edit) -> Result<String, Fault> {
    let id = edit.start(ctx, tell)?;
    *last() = Some((edit, id));
    Ok(format!("taken as {}", short(id)))
}

/// Tells the end of an order.
#[expect(
    clippy::unnecessary_wraps,
    reason = "what runs at an end may fail, and the log says so"
)]
fn tell(_: &Ctx<'_>, outcome: Outcome<Done>) -> Result<()> {
    match outcome {
        Outcome::Ended(done) => {
            info!("arena: the end of {}{}", short(done.id), told(&done));
        }
        Outcome::Lost => info!("arena: SoulEdit has gone without a word"),
    }
    Ok(())
}

fn told(done: &Done) -> String {
    let (kind, end) = (done.kind.word(), done.end.word());
    let why = done.text.as_ref().map(|why| format!(", {why}"));
    let numbers = format!("{} changed, {} left out", done.changed, done.left_out);
    let clipboard = done.clipboard.as_ref();
    let clipboard = clipboard.map(|it| format!(", {}", clipboards::about(it)));
    let file = done.file.as_ref().map(|file| format!(", file {file}"));
    let more: String = [clipboard, file, why].into_iter().flatten().collect();
    format!(": {kind} {end}, {numbers}{more}")
}

/// Enough of an id to recognise it by.
fn short(id: Uuid) -> String {
    format!("{:08x}", id.to_u128() >> 96)
}

/// Fills in what is typed as `field=value`.
fn with_fields(edit: Edit, fields: &str) -> Result<Edit, Fault> {
    fields.split_whitespace().try_fold(edit, |mut edit, field| {
        let (name, value) = field.split_once('=').unwrap_or((field, "true"));
        let is_yes = value == "true";
        Ok(match name {
            "mask" => edit.replacing(value),
            "player" => edit.player(match value {
                "nobody" => Uuid::from_u128(1),
                name => Player::find(name)?.uuid(),
            }),
            "protect" => edit.protect(is_yes),
            "pay" => edit.pay(is_yes),
            "limit" => edit.limit(value.parse().unwrap_or(0)),
            "history" => edit.history(Whose::from(value)),
            "clipboard" => edit.clipboard(value),
            "turn" => edit.turned(value.parse().unwrap_or(0.0)),
            "flip" => edit.flipped(Axis::from(value)),
            "air" if !is_yes => edit.without_air(),
            "entities" if is_yes => edit.with_entities(),
            "biomes" if is_yes => edit.with_biomes(),
            // Where, which is read elsewhere.
            "at" | "section" | "half" => edit,
            "tell" if is_yes => edit.tell(),
            // So that an edit takes its time.
            "high" => {
                let [min, max] = ARENA;
                let y = value.parse().unwrap_or(max.y);
                let (x, z) = (max.x + 240, max.z + 240);
                edit.area = Some(arena([min, BlockPos { x, y, z }]));
                edit
            }
            _ => return Err(Error::msg(format!("there is no field {name}")).into()),
        })
    })
}

/// How long the call for an edit takes, which returns long before the edit is over.
fn cost(ctx: &Ctx<'_>, pattern: &str) -> Result<String, Fault> {
    let mut took = Vec::new();
    for _ in 0..40 {
        let one = arena([ARENA[0]; 2]);
        let edit = Edit::set(one, pattern).history(Whose::Nobody);
        let start = Instant::now();
        edit.start(ctx, |_, _| Ok(()))?;
        took.push(start.elapsed().as_secs_f64() * 1e6);
    }
    took.sort_by(f64::total_cmp);
    let at = |place: usize| took.get(place).copied().unwrap_or_default();
    let kinds = pattern.split(',').count();
    Ok(format!(
        "{:.0} µs a call with {kinds} blocks, {:.0} at best, {:.0} at worst",
        at(20),
        at(0),
        at(39)
    ))
}

/// Plays a panel for the pages, on a thread of its own, since it waits for the disk.
fn pages() -> Result<String, Fault> {
    let trial = || {
        let start = Instant::now();
        let trial = Trial::on_server("souledit");
        let faults = trial
            .example("limits", "builders", BTreeMap::new())
            .faults();
        for fault in &faults {
            info!("arena finds on a page: {fault}");
        }
        let (count, seconds) = (faults.len(), start.elapsed().as_secs_f32());
        info!("arena has tried the pages in {seconds:.1} s, {count} faults");
    };
    let thread = thread::Builder::new().name("arena-pages".to_owned());
    thread
        .spawn(trial)
        .map_err(|error| Error::msg(error.to_string()))?;
    Ok("begun".to_owned())
}

struct ArenaPlugin;

impl Plugin for ArenaPlugin {
    fn load(load: &mut Load<Self>) -> Result<Self> {
        Kit::<Arena>::new("arena", COMMANDS, |_| ()).load(load)?;
        EDITS.listen(load)?;
        selections::listen(load)?;
        let brushes = brushes::all().into_iter();
        let all = brushes.fold(patterns::all(), Extension::brush);
        all.register(load, "arena")?;
        Ok(Self)
    }
}

sdk::export_plugin!(ArenaPlugin);
