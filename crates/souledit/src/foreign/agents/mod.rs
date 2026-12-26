//! What AI agents build with, as functions by the agreement of `SoulKit` (`docs/tools.md` there).
//! Whoever offers them to agents, such as `SoulMCP`, need not know `SoulEdit`.
//!
//! An agent has clipboards and a history of its own, by the name the calling plugin gives. Its edits
//! run through the same orders as those of other plugins, keep out of places that belong to somebody
//! ([`owners`]), and end as an answer that [`works`] keeps. For a player who has allowed it an agent
//! builds as they would themself ([`behalf`]).

mod behalf;
mod owners;
mod records;
mod works;

use std::fmt::Write;
use std::sync::Arc;

use souledit_api::clipboard;
use souledit_commands::foreign::{
    self as foreign, Bound as Binding, BuildPart, EditRequest, Ended, Ending, Keeper, Kind, Making,
    Pasting, Plugin, Refused, Step,
};
use souledit_commands::session::Slot;
use souledit_core::common::pos::{BlockBox, BlockPos};
use souledit_core::common::shape::{Cylinder, Ellipsoid, Shape, Shell, Tapered};
use souledit_core::common::state::Axis;
use souledit_core::history::{Direction, EditInfo, Entry};
use souledit_core::pattern::{Drawing, NoDrawing};
use soulkit_api::tools::{Bound, Caller, Follow, Instead, Progress, Tool, Tools, WorldName};
use soulkit_api::{Fault, Reason, Shape as Sent};
use soulkit_server::api::Gate;
use soulkit_server::sdk::prelude::*;
use soulkit_server::sdk::{self, Concurrent, World};
use soulkit_server::worlds;

use super::{around, bound_around, cancel, orders, words};
use crate::plugin::SoulEdit;
use crate::server::{Shared, random, unix_ms};
use owners::{Keeping, Known, Need};
use records::{
    Along, Build, Builds, Built, Copy, Count, Form, Held, Load as LoadOne, Look, Named, Part,
    Place, Save, Schematics, Seen, There, Which,
};
use works::Whom;
pub use works::Works;

const GUIDE: &str = include_str!("guide.md");

/// Letters of the name of an agent that count.
const MOST_NAMED: usize = 64;
/// Letters of the name of a build.
const MOST_CALLED: usize = 60;
/// Steps of a build.
const MOST_STEPS: usize = 256;
/// Kinds of blocks and places in an answer.
const MOST_SHOWN: usize = 40;
/// Builds in a list, and schematics.
const MOST_BUILDS: usize = 30;
const MOST_SCHEMATICS: usize = 200;
/// Edits of a player that are looked through for builds of an agent.
const MOST_LOOKED_AT: usize = 200;
/// Places named in a question.
const MOST_ASKED: usize = 10;
/// No world reaches further.
const FARTHEST: u32 = 30_000_000;

/// What the functions keep to that change the world.
const ALL: [Bound; 3] = [Bound::Player, Bound::Area, Bound::Blocks];

/// Offers the functions.
pub fn register(load: &mut Load<SoulEdit, Concurrent>, gate: &Gate) -> Result<()> {
    Tools::new(load, "souledit")
        .guide(GUIDE.trim_end())
        .watched(gate.clone())
        .in_background()
        .add_by(
            Tool::read(
                "look",
                "Counts the blocks in a box and names the regions and plots there with their owners. \
                 Use it before you build. It does not say where each block is: world.blocks or a function like it does.",
            )
            .title("Look at an area")
            .long()
            .foreign(),
            |plugin, _, caller, input| look(&plugin.shared, caller, &input),
        )
        .add_by(
            Tool::change(
                "build",
                "Builds in one go: sets and replaces blocks with shapes, drawings of layers and \
                 clipboards, and changes biomes. All steps are one build that one undo takes back. What belongs to somebody \
                 else is left out, and the answer says how much and whose. Read the guide first for \
                 how steps, patterns and doors are written.",
            )
            .title("Build")
            .heeds(ALL)
            .long()
            .undo()
            .preview()
            .foreign(),
            |plugin, _, caller, input| build(&plugin.shared, caller, input),
        )
        .add_by(
            Tool::change(
                "undo",
                "Takes back one of your builds: the latest one in the world, or the one you name. \
                 Builds are taken back only here, not with other undo functions. Edits of players are \
                 never touched.",
            )
            .title("Undo a build")
            .heeds(ALL)
            .long()
            .undo()
            .foreign(),
            |plugin, _, caller, input| replay(&plugin.shared, caller, &input, Direction::Undo),
        )
        .add_by(
            Tool::change(
                "redo",
                "Repeats a build that was taken back: the one taken back last in the world, or the one \
                 you name.",
            )
            .title("Repeat a build")
            .heeds(ALL)
            .long()
            .undo()
            .foreign(),
            |plugin, _, caller, input| replay(&plugin.shared, caller, &input, Direction::Redo),
        )
        .add_by(
            Tool::read(
                "builds",
                "Lists your builds in a world, the latest first, with their ids for undo and redo.",
            )
            .title("List builds")
            .heeds([Bound::Player]),
            |plugin, _, caller, input| builds(&plugin.shared, caller, &input),
        )
        .add_by(
            Tool::change(
                "copy",
                "Copies a box into one of your clipboards, if wanted with entities and biomes. The world \
                 stays as it is. Paste it with a step of build, also in another world.",
            )
            .title("Copy an area")
            // It changes nothing in the world.
            .heeds([Bound::Area])
            .long(),
            |plugin, _, caller, input| copy(&plugin.shared, caller, input),
        )
        .add_by(
            Tool::read(
                "schematics",
                "Lists the schematics on the server: buildings in files that can be loaded.",
            )
            .title("List schematics")
            .foreign(),
            |plugin, _, caller, input| schematics(&plugin.shared, caller, &input),
        )
        .add_by(
            Tool::change(
                "load",
                "Loads a schematic into one of your clipboards and says how large it is. The world stays \
                 as it is. Paste it with a step of build.",
            )
            .title("Load a schematic")
            .long()
            .foreign(),
            |plugin, _, caller, input| load_one(&plugin.shared, caller, input),
        )
        .add_by(
            Tool::change(
                "save",
                "Saves one of your clipboards as a schematic, a file on the server that players can load \
                 too.",
            )
            .title("Save a schematic")
            .long(),
            |plugin, _, caller, input| save(&plugin.shared, caller, input),
        )
        .orders(|plugin, _, caller, follow| follow_one(&plugin.shared, caller, &follow))
        .register()?;
    Ok(())
}

/// The agent behind a call, for whom clipboards and builds are kept.
fn agent(caller: &Caller<'_>) -> Plugin {
    let name = caller.agent.as_deref().unwrap_or_default();
    let name: String = name.chars().take(MOST_NAMED).collect();
    Plugin::agent(caller.plugin, &name)
}

fn new_id() -> u128 {
    u128::from(random()) << 64 | u128::from(random())
}

/// An id as agents see it.
fn shown(id: u128) -> String {
    format!("{id:032x}")
}

fn read_id(id: &str) -> Option<u128> {
    let id = id.replace('-', "");
    (id.len() == 32 && !id.starts_with('+')).then(|| u128::from_str_radix(&id, 16).ok())?
}

/// The world with a name or id, and its id.
fn world(named: &WorldName) -> Result<(World, String), Fault> {
    let world = worlds::find(&named.0);
    let known = world.and_then(|world| Some((world, worlds::name(world)?.id)));
    known.ok_or_else(|| {
        let text = format!("no world {} is loaded", named.0);
        soulkit_api::Refused::new(Reason::NotLoaded, text).into()
    })
}

/// The box between two corners.
fn between(from: sdk::BlockPos, to: sdk::BlockPos) -> Result<BlockBox, Refused> {
    let corners = [("from", from), ("to", to)].map(|(field, at)| near(field, at));
    let [from, to] = corners;
    Ok(BlockBox::new(from?, to?))
}

fn near(field: &'static str, at: sdk::BlockPos) -> Result<BlockPos, Refused> {
    let is_near = [at.x, at.y, at.z]
        .iter()
        .all(|n| n.unsigned_abs() <= FARTHEST);
    let far = || Refused::Wrong(field, "it is outside of all worlds".to_owned());
    is_near.then(|| words::block(at)).ok_or_else(far)
}

const fn sent(BlockPos { x, y, z }: BlockPos) -> sdk::BlockPos {
    sdk::BlockPos { x, y, z }
}

/// Gives an order whose end `tells` puts into words, and says that it goes on.
fn begin<T>(
    shared: &Arc<Shared>,
    by: &Plugin,
    (id, whom): (u128, Whom),
    tells: impl Fn(&Shared, &Ended) -> Progress + Send + 'static,
    give: impl FnOnce() -> Result<T, Fault>,
) -> Instead {
    let (works, of) = (&shared.foreign.agents, Arc::downgrade(shared));
    let tells = move |ended: &Ended| match of.upgrade() {
        Some(shared) => tells(&shared, ended),
        None => Progress::failed("SoulEdit has stopped"),
    };
    let player = whom.player;
    // Before it is given, for it can be over at once.
    works.add(id, by.clone(), shared.now_ms(), (whom, Box::new(tells)));
    match give() {
        Ok(_) => {
            // They may have left just before the order was known.
            if player.is_some_and(|player| shared.state.sessions.present(player).is_none()) {
                let _ = cancel(shared, by, sdk::Uuid::from_u128(id));
            }
            Instead::Order(shown(id))
        }
        Err(fault) => {
            works.remove(id);
            fault.into()
        }
    }
}

fn follow_one(
    shared: &Arc<Shared>,
    caller: &Caller<'_>,
    follow: &Follow,
) -> Result<Progress, Instead> {
    let missing = || Fault::from(soulkit_api::Refused::not_found("order"));
    let id = read_id(&follow.order).ok_or_else(missing)?;
    let by = shared.foreign.agents.by(id).ok_or_else(missing)?;
    if by != agent(caller) {
        return Err(missing().into());
    }
    if follow.cancel {
        cancel(shared, &by, sdk::Uuid::from_u128(id))?;
    }
    let status = shared.foreign.orders.status(&by, id, shared.now_ms());
    let due = status.as_ref().and_then(|status| {
        let (works, now) = (&shared.foreign.agents, shared.now_ms());
        works.to_refresh(id, status, now)
    });
    if let Some(keeping) = due {
        keeping.refresh();
    }
    let progress = status.and_then(|status| shared.foreign.agents.progress(id, &status));
    Ok(progress.ok_or_else(missing)?)
}

/// Stops what agents do for a player who has left.
pub fn left(shared: &Arc<Shared>, player: sdk::Uuid) {
    for (by, id) in shared.foreign.agents.of_player(player.to_u128()) {
        // Known no more, or over.
        let _ = cancel(shared, &by, sdk::Uuid::from_u128(id));
    }
}

/// What an agent is bound to, for the texts of its edit.
fn binding(caller: &Caller<'_>) -> Binding {
    Binding {
        player: caller.player.map(sdk::Uuid::to_u128),
        area: caller.area.as_ref().map(owners::area_of),
    }
}

/// Refuses a world in which the agent has no area.
fn check_world(caller: &Caller<'_>, world: &str) -> Result<(), Instead> {
    match &caller.area {
        Some(area) if area.world != world => {
            let text = format!(
                "this agent may build only in an area of the world {}",
                area.world
            );
            Err(soulkit_api::Refused::new("outside".into(), text).into())
        }
        _ => Ok(()),
    }
}

/// Refuses what only a stranger may ask a person for: a player agrees to nothing for others.
fn check_owned(caller: &Caller<'_>, includes_owned: bool) -> Result<(), Instead> {
    if caller.player.is_none() || !includes_owned {
        return Ok(());
    }
    let text =
        "for a player only what they may change themself can be changed: leave out include-owned";
    Err(soulkit_api::Refused::new(Reason::Closed, text).into())
}

/// Why an order has not come to its end; `None` if it has.
fn unfinished(shared: &Shared, ended: &Ended, id: Option<u128>) -> Option<Progress> {
    let why = match &ended.end {
        Ending::Done => return None,
        Ending::Cancelled => "It was stopped".to_owned(),
        Ending::Stopped => "SoulEdit has stopped".to_owned(),
        Ending::Limit => "It has reached the most blocks an edit may change".to_owned(),
        Ending::Failed(why) => shared.texts.plain(why).trim_end_matches('.').to_owned(),
    };
    let blocks = ended.changed;
    Some(Progress::failed(match id {
        Some(id) if blocks > 0 => format!(
            "{why}. {blocks} blocks were changed until then; undo with the build {} takes them back",
            shown(id)
        ),
        _ if blocks > 0 => format!("{why}. {blocks} blocks were changed until then"),
        _ => format!("{why}. Nothing was changed"),
    }))
}

/// Why something was left out.
#[derive(Clone, Copy)]
struct Reasons {
    /// Whether there are plugins that cannot say whose a place is.
    others: bool,
    is_for_player: bool,
    /// Blocks outside of the area of the agent.
    outside: u64,
    /// Whether whole parts of it lie there, which nobody has counted.
    is_cut: bool,
}

/// What was left out, in words, besides what `built` tells in numbers.
fn remarks(ended: &Ended, built: &Built, reasons: Reasons) -> Option<String> {
    let mut texts = Vec::new();
    if reasons.is_cut || reasons.outside > 0 {
        let what =
            "What lies outside of the area this agent may build in was left out. Tell the user.";
        texts.push(what.to_owned());
        if reasons.is_cut {
            texts.push("The number of blocks left out does not hold all of that.".to_owned());
        }
    }
    let owned: u64 = built.owned.iter().map(|left| left.blocks).sum();
    let more = built.left_out.saturating_sub(owned + reasons.outside);
    if owned > 0 {
        let why = if reasons.is_for_player {
            "the player may not build there, or only as an operator"
        } else {
            "the place belongs to somebody"
        };
        texts.push(format!(
            "{owned} blocks were left out because {why}. Tell the user."
        ));
    }
    if more > 0 {
        let why = if reasons.is_for_player {
            "the player may not build there, only as an operator, or may not place these blocks"
        } else if reasons.others {
            "a plugin protects the place"
        } else {
            "the settings of SoulEdit do not allow these blocks"
        };
        texts.push(format!("{more} blocks were left out because {why}."));
    }
    if ended.unpaid > 0 {
        texts.push(format!(
            "{} blocks were left out because the player lacks the items for them.",
            ended.unpaid
        ));
    }
    if ended.not_loaded > 0 {
        let chunks = ended.not_loaded;
        texts.push(format!(
            "{chunks} chunks do not exist yet and are not counted."
        ));
    }
    (!texts.is_empty()).then(|| texts.join(" "))
}

/// Which places an edit keeps out of, once a person has been asked if it shall not.
fn keeping(
    known: &Known,
    (world, name): (World, &str),
    within: &BlockBox,
    caller: &Caller<'_>,
    (includes_owned, what): (bool, &str),
) -> Result<Keeping, Instead> {
    check_owned(caller, includes_owned)?;
    let mut there: Vec<_> = known.owned().map(owners::Place::whose).collect();
    if known.has_more {
        there.push("places that other plugins protect".to_owned());
    }
    if includes_owned && !there.is_empty() && !caller.confirmed && !caller.preview {
        let more = there.len().saturating_sub(MOST_ASKED);
        there.truncate(MOST_ASKED);
        let mut there = there.join("; ");
        if more > 0 {
            let _ = write!(there, "; and {more} more");
        }
        let [min, max] = [within.min(), within.max()];
        return Err(Instead::Ask(format!(
            "{what} in {name}, from {} {} {} to {} {} {}, may also change what belongs to others: {there}.",
            min.x, min.y, min.z, max.x, max.y, max.z
        )));
    }
    Ok(Keeping::new(
        known,
        (world, name),
        within,
        caller,
        includes_owned,
    ))
}

fn build(shared: &Arc<Shared>, caller: &Caller<'_>, input: Build) -> Result<Built, Instead> {
    let (at, name) = world(&input.world)?;
    let count = input.name.chars().count();
    if !(1..=MOST_CALLED).contains(&count) || input.name.contains(char::is_control) {
        let what = format!("it has 1 to {MOST_CALLED} letters in one line");
        return Err(words::wrong("name", &what).into());
    }
    if input.steps.len() > MOST_STEPS {
        let what = format!("there are at most {MOST_STEPS} in one build");
        return Err(words::wrong("steps", &what).into());
    }
    check_world(caller, &name)?;
    check_owned(caller, input.include_owned)?;
    if let Some(player) = caller.player {
        let needed: Vec<_> = input.steps.iter().flat_map(behalf::needed).collect();
        behalf::check(shared, player, needed)?;
    }
    let by = agent(caller);
    let parts = input.steps.into_iter().enumerate();
    let parts = parts.map(|(number, step)| {
        let part = part(&name, step);
        part.map_err(|why| Refused::InPart(number, Box::new(why)))
    });
    let parts = parts.collect::<Result<Vec<_>, _>>();
    let parts = parts.map_err(|refused| words::fault(&shared.texts, &refused))?;

    let id = new_id();
    let player = caller.player.map(sdk::Uuid::to_u128);
    let keeper = match player {
        _ if caller.preview => Keeper::Nobody,
        Some(_) => Keeper::Player,
        None => Keeper::Plugin,
    };
    let request = EditRequest {
        id,
        step: Step::Build {
            world: name.clone(),
            name: input.name.clone(),
            parts,
        },
        player,
        // `Keeping` sees to it, also where the player has switched it off for themself.
        protect: Some(false),
        pay: caller.preview.then_some(false),
        limit: caller.blocks,
        keeper: Some(keeper),
        tell: None,
    };
    let bound = binding(caller);
    let mut edit = bound_around(shared, &by, bound, |around| around.edit(&by, request))?;
    let is_cut = edit.is_cut;
    let within = edit.edit.operation.bounds();
    let known = Known::around(&name, &within, Need::change(caller.player))?;
    let what = (input.include_owned, &*format!("The build “{}”", input.name));
    let keeping = keeping(&known, (at, &name), &within, caller, what)?;
    let guard = Some(Box::new(keeping.clone()) as Box<_>);
    let limit = edit.edit.limit;
    let creates = edit.edit.generate;
    if caller.preview {
        // Not even new chunks.
        edit.edit.generate = false;
    }
    let would_come = match edit.edit.entities.take_if(|_| caller.preview) {
        Some(mut entities) => entities.added().map_or(0, |all| all.len()),
        None => 0,
    };
    let whom = Whom {
        player,
        keeping: Some(keeping.clone()),
    };
    let (called, others) = (input.name, known.has_more);
    let tells = move |shared: &Shared, ended: &Ended| {
        let would = keeping.would_change();
        let id = would.is_none().then_some(id);
        if let Some(progress) = unfinished(shared, ended, id) {
            return progress;
        }
        let changed = would.unwrap_or(ended.changed);
        let mut built = Built {
            build: id.filter(|_| changed > 0).map(shown),
            name: Some(called.clone()),
            changed,
            entities: ended.entities,
            left_out: ended.left_out.saturating_sub(would.unwrap_or(0)),
            owned: keeping.left_out(),
            text: None,
        };
        let reasons = Reasons {
            others,
            is_for_player: player.is_some(),
            outside: keeping.outside(),
            is_cut,
        };
        let mut text = remarks(ended, &built, reasons).unwrap_or_default();
        if would.is_some() {
            let first = match limit {
                Some(limit) if changed > limit => {
                    format!("Nothing was changed. This is more than the {limit} blocks allowed.")
                }
                _ => "Nothing was changed, this is a preview.".to_owned(),
            };
            text = format!("{first} {text}");
            if ended.not_loaded > 0 && creates {
                text.push_str(" The build itself creates these chunks.");
            }
            if would_come > 0 {
                let _ = write!(text, " Up to {would_come} entities would come with it.");
            }
        } else if changed + ended.entities + built.left_out == 0 && !is_cut {
            text.push_str(" Nothing was changed: all these blocks are there already.");
        }
        let text = text.trim();
        built.text = (!text.is_empty()).then(|| text.to_owned());
        Progress::done(built)
    };
    let give = || orders::guarded(shared, &by, (id, Kind::Set, player, keeper), edit, guard);
    Err(begin(shared, &by, (id, whom), tells, give))
}

/// What a step does, if its fields fit together.
fn part(world: &str, step: records::Step) -> Result<BuildPart, Refused> {
    let wrong = |field, what: &str| Refused::Wrong(field, what.to_owned());
    let records::Step {
        shape,
        from,
        to,
        part,
        pattern,
        biome,
        layers,
        legend,
        repeat,
        clipboard,
        at,
        turn,
        flip,
        air,
        entities,
        biomes,
        replace,
    } = step;
    if shape.is_none() && biome.is_some() {
        return Err(wrong("biome", "only a shape has one"));
    }
    if clipboard.is_none() && (entities || biomes) {
        let field = if entities { "entities" } else { "biomes" };
        return Err(wrong(field, "only a clipboard has them"));
    }
    let making = match (shape, layers, clipboard) {
        (Some(form), None, None) => {
            if at.is_some() {
                return Err(wrong("at", "a shape lies between from and to"));
            }
            let from = from.ok_or_else(|| wrong("from", "a shape needs it"))?;
            let to = to.ok_or_else(|| wrong("to", "a shape needs it"))?;
            let area = between(from, to)?;
            let all: Arc<dyn Shape> = match form {
                Form::Sphere => Arc::new(Ellipsoid::inside(&area)),
                Form::Cylinder => Arc::new(Cylinder::inside(&area)),
                Form::Cone => Arc::new(Tapered::cone(area)),
                Form::Pyramid => Arc::new(Tapered::pyramid(area)),
                _ => Arc::new(area),
            };
            let shape: Arc<dyn Shape> = match part {
                Part::Shell => Arc::new(Shell::closed(all)),
                Part::Walls => Arc::new(Shell::open(all)),
                _ => all,
            };
            if pattern.is_none() && biome.is_none() {
                return Err(wrong("pattern", "a shape needs it, or a biome"));
            }
            Making::Fill(shape, pattern)
        }
        (None, Some(layers), None) => {
            let at = at.ok_or_else(|| wrong("at", "a drawing needs it"))?;
            if pattern.is_some() {
                return Err(wrong("pattern", "a drawing has patterns in its legend"));
            }
            let mut letters = Vec::new();
            let mut patterns = Vec::new();
            for (letter, pattern) in legend {
                let mut one = letter.chars();
                let (Some(letter), None) = (one.next(), one.next()) else {
                    return Err(Refused::Wrong(
                        "legend",
                        format!("“{letter}” is not a single letter"),
                    ));
                };
                letters.push(letter);
                patterns.push(pattern);
            }
            let drawing = Drawing::new(near("at", at)?, &layers, &letters, repeat);
            let drawing = drawing.map_err(|why| {
                Refused::Wrong(
                    "layers",
                    match why {
                        NoDrawing::Empty => {
                            "there is no letter in them, or they leave the world".to_owned()
                        }
                        NoDrawing::Unknown(letter, layer, row) => format!(
                            "the letter “{letter}” in layer {layer}, row {row}, counted from 0, is not \
                             in the legend"
                        ),
                        NoDrawing::Letters => {
                            format!("the legend has more than {} letters", Drawing::MOST_LETTERS)
                        }
                        NoDrawing::Large => {
                            format!("they have more than {} places", Drawing::MOST_PLACES)
                        }
                    },
                )
            })?;
            Making::Draw(Arc::new(drawing), patterns)
        }
        (None, None, Some(clipboard)) => {
            let at = at.ok_or_else(|| wrong("at", "a clipboard needs it"))?;
            if pattern.is_some() {
                return Err(wrong("pattern", "a clipboard has its own blocks"));
            }
            Making::Paste(Pasting {
                clipboard,
                world: world.to_owned(),
                at: near("at", at)?,
                flip: flip.map(|axis| match axis {
                    Along::Y => Axis::Y,
                    Along::Z => Axis::Z,
                    _ => Axis::X,
                }),
                turn: turn.into(),
                air,
                entities,
                biomes,
                mask: None,
            })
        }
        (None, None, None) => {
            return Err(wrong("shape", "a step has a shape, layers or a clipboard"));
        }
        _ => {
            let what = "a step has either a shape or layers or a clipboard, not two of them";
            return Err(wrong("shape", what));
        }
    };
    Ok(BuildPart {
        making,
        mask: replace,
        biome,
    })
}

fn look(shared: &Arc<Shared>, caller: &Caller<'_>, input: &Look) -> Result<Seen, Instead> {
    let by = agent(caller);
    let (_, name) = world(&input.world)?;
    let fault = |refused| words::fault(&shared.texts, &refused);
    let within = between(input.from, input.to).map_err(fault)?;
    let mask = input.mask.as_deref();
    let (edit, counted) = around(shared, &by, |around| {
        around.count(name.clone(), within, mask)
    })?;
    let within = edit.edit.operation.bounds();
    let known = Known::around(&name, &within, Need::Look)?;
    let id = new_id();
    let tells = move |shared: &Shared, ended: &Ended| {
        if let Some(progress) = unfinished(shared, ended, None) {
            return progress;
        }
        let all = counted.get().map(Vec::as_slice).unwrap_or_default();
        let blocks = all.iter().take(MOST_SHOWN).map(|(block, count)| Count {
            block: block.clone(),
            count: *count,
        });
        let places = known.places.iter().take(MOST_SHOWN).map(|place| {
            let bounds = place.bounds().and_then(|all| all.intersection(&within));
            let bounds = bounds.unwrap_or(within);
            Place {
                kind: place.kind.to_owned(),
                name: place.name.clone(),
                owners: place.owners.clone(),
                left_out: place.is_owned,
                from: sent(bounds.min()),
                to: sent(bounds.max()),
            }
        });
        let mut texts = Vec::new();
        if known.places.len() > MOST_SHOWN {
            let more = known.places.len() - MOST_SHOWN;
            texts.push(format!("There are {more} more places."));
        }
        if known.owned().next().is_some() {
            let what = "`left-out` is for builds without `for`: those for a player change what this \
                        player may change.";
            texts.push(what.to_owned());
        }
        if known.has_more {
            texts.push("Other plugins protect a part of the world, too.".to_owned());
        }
        if ended.not_loaded > 0 {
            let chunks = ended.not_loaded;
            texts.push(format!(
                "{chunks} chunks do not exist yet and are not counted. A build creates \
                 them, unless the settings of SoulEdit forbid it."
            ));
        }
        Progress::done(Seen {
            blocks: blocks.collect(),
            more: u64::try_from(all.len().saturating_sub(MOST_SHOWN)).unwrap_or(0),
            places: places.collect(),
            text: (!texts.is_empty()).then(|| texts.join(" ")),
        })
    };
    let how = (id, Kind::Copy, None, Keeper::Nobody);
    let give = || orders::guarded(shared, &by, how, edit, None);
    Err(begin(shared, &by, (id, Whom::default()), tells, give))
}

/// A build in the history of an agent, or one of its builds in that of the player for whom it asks,
/// which has to lie in this world. For a player it has to be the next one of their history, as with
/// `//undo`. Answers how many blocks it has changed, too.
fn find(
    shared: &Shared,
    (by, player): (&Plugin, Option<sdk::Uuid>),
    (world, id): (&str, Option<&str>),
    direction: Direction,
) -> Result<(EditInfo, u64), Fault> {
    let slot = session(shared, by, player)?;
    let history = shared.state.sessions.history(&slot);
    let history = history.map_err(|error| Error::msg(error.to_string()))?;
    // Histories know a world by its identity, which stays with it.
    let world = &*shared.state.worlds.key(world);
    let missing = || {
        Fault::from(soulkit_api::Refused::not_found(
            "such build of yours in this world",
        ))
    };
    let is_own = |info: &EditInfo| player.is_none() || is_by(by, &info.command);
    let info = match id {
        None if player.is_some() => {
            let next = |entry: &&Entry| foreign::is_next(&history, entry.number, direction);
            let entries = history.entries();
            let next = entries.iter().find(next).ok_or_else(missing)?;
            history.info(next.number).ok()
        }
        None => foreign::latest(&history, world, direction),
        Some(id) => {
            let entry = read_id(id).and_then(|id| history.find(id).ok()?);
            entry.and_then(|entry| history.info(entry.number).ok())
        }
    };
    let Some(info) = info.filter(|info| info.world == world && is_own(info)) else {
        if player.is_some() && id.is_none() {
            let text = "the next one in the history of the player is no build of yours in this world; \
                        they can go through it with //undo and //redo";
            return Err(soulkit_api::Refused::not_found(text).into());
        }
        return Err(missing());
    };
    let entry = history.find(info.id).ok().flatten().ok_or_else(missing)?;
    if player.is_some()
        && entry.is_undone == (direction == Direction::Redo)
        && !foreign::is_next(&history, entry.number, direction)
    {
        let text = "the player has other edits after this one, which come first; they can go through \
                    them with //undo and //redo";
        return Err(soulkit_api::Refused::new(Reason::Conflict, text).into());
    }
    Ok((info, entry.changed))
}

/// The session with the history that holds an agent's builds.
fn session(shared: &Shared, by: &Plugin, player: Option<sdk::Uuid>) -> Result<Arc<Slot>, Fault> {
    let sessions = &shared.state.sessions;
    match player {
        None => Ok(sessions.join(by.sender())),
        Some(player) => sessions
            .present(player.to_u128())
            .ok_or_else(|| words::fault(&shared.texts, &Refused::Offline)),
    }
}

/// Whether the history says that this agent has made an edit.
fn is_by(by: &Plugin, command: &str) -> bool {
    let rest = command.strip_prefix(by.id());
    rest.is_some_and(|rest| rest.starts_with(": "))
}

/// What an agent has called a build.
fn called(command: &str) -> &str {
    command.split_once(": ").map_or(command, |(_, name)| name)
}

fn replay(
    shared: &Arc<Shared>,
    caller: &Caller<'_>,
    input: &Which,
    direction: Direction,
) -> Result<Built, Instead> {
    let by = agent(caller);
    let (at, world) = world(&input.world)?;
    check_world(caller, &world)?;
    check_owned(caller, input.include_owned)?;
    if let Some(player) = caller.player {
        let needed = match direction {
            Direction::Undo => "souledit.history.undo",
            Direction::Redo => "souledit.history.redo",
        };
        behalf::check(shared, player, [needed])?;
    }
    let whose = (&by, caller.player);
    let (info, blocks) = find(shared, whose, (&world, input.build.as_deref()), direction)?;
    if let Some(most) = caller.blocks.filter(|&most| blocks > most) {
        let text = format!("this changes up to {blocks} blocks, and {most} are allowed now");
        return Err(soulkit_api::Refused::new(Reason::Limit, text).into());
    }
    let known = Known::around(&world, &info.bounds, Need::change(caller.player))?;
    let called = called(&info.command).to_owned();
    let what = match direction {
        Direction::Undo => "To take back",
        Direction::Redo => "To repeat",
    };
    let what = (
        input.include_owned,
        &*format!("{what} the build “{called}”"),
    );
    let keeping = keeping(&known, (at, &world), &info.bounds, caller, what)?;
    let guard = Some(Box::new(keeping.clone()) as Box<_>);
    let area = caller.area.as_ref().map(owners::area_of);
    let is_cut = area.is_some_and(|area| area.union(&info.bounds) != area);
    let (id, build, others) = (new_id(), info.id, known.has_more);
    let player = caller.player.map(sdk::Uuid::to_u128);
    let whom = Whom {
        player,
        keeping: Some(keeping.clone()),
    };
    let tells = move |shared: &Shared, ended: &Ended| {
        if let Some(progress) = unfinished(shared, ended, None) {
            return progress;
        }
        let mut built = Built {
            build: Some(shown(build)),
            name: Some(called.clone()),
            changed: ended.changed,
            entities: ended.entities,
            left_out: ended.left_out,
            owned: keeping.left_out(),
            text: None,
        };
        let reasons = Reasons {
            others,
            is_for_player: player.is_some(),
            outside: keeping.outside(),
            is_cut,
        };
        built.text = remarks(ended, &built, reasons);
        if ended.changed + ended.entities + ended.left_out == 0 && !is_cut {
            let done = match direction {
                Direction::Undo => "taken back",
                Direction::Redo => "there",
            };
            built.text = Some(format!("Nothing was changed: the build is {done} already."));
        }
        Progress::done(built)
    };
    let again = souledit_api::Again {
        id: sdk::Uuid::from_u128(id),
        edit: sdk::Uuid::from_u128(build),
    };
    let give = || orders::replay(shared, (&by, player), &again, direction, guard);
    Err(begin(shared, &by, (id, whom), tells, give))
}

fn builds(shared: &Arc<Shared>, caller: &Caller<'_>, input: &There) -> Result<Builds, Instead> {
    let by = agent(caller);
    let (_, world) = world(&input.world)?;
    let slot = session(shared, &by, caller.player)?;
    let history = shared.state.sessions.history(&slot);
    let history = history.map_err(|error| Fault::from(Error::msg(error.to_string())))?;
    let now = unix_ms();
    let all = foreign::builds(
        &history,
        Some(&shared.state.worlds.key(&world)),
        if caller.player.is_some() {
            MOST_LOOKED_AT
        } else {
            MOST_BUILDS
        },
    )
    .into_iter();
    let is_own =
        |build: &foreign::Build| caller.player.is_none() || is_by(&by, &build.info.command);
    let all = all
        .filter(is_own)
        .take(MOST_BUILDS)
        .map(|build| records::Known {
            build: shown(build.info.id),
            name: called(&build.info.command).to_owned(),
            changed: build.changed,
            from: sent(build.info.bounds.min()),
            to: sent(build.info.bounds.max()),
            minutes_ago: now.saturating_sub(build.info.time_ms) / 60_000,
            undone: build.is_undone,
            stopped: !build.is_complete,
        });
    Ok(Builds {
        builds: all.collect(),
    })
}

/// What becomes of a clipboard, in words.
fn held(shared: &Shared, ended: &Ended) -> Progress {
    if let Some(progress) = unfinished(shared, ended, None) {
        return progress;
    }
    let about = ended.found.clipboard.clone().map(words::about);
    let remarks = ended.found.remarks.iter();
    let remarks: Vec<_> = remarks.map(|remark| shared.texts.plain(remark)).collect();
    Progress::done(Held {
        clipboard: about.as_ref().map(|about| about.name.clone()),
        size: about.as_ref().map(|about| about.size),
        lowest: about.as_ref().map(|about| {
            let at = about.origin;
            #[rustfmt::skip]
            let lowest = sdk::BlockPos { x: -at.x, y: -at.y, z: -at.z };
            lowest
        }),
        entities: about.as_ref().map(|about| about.entities),
        blocks: about.map(|about| about.blocks),
        schematic: ended.found.file.clone(),
        text: (!remarks.is_empty()).then(|| remarks.join(" ")),
    })
}

fn copy(shared: &Arc<Shared>, caller: &Caller<'_>, input: Copy) -> Result<Held, Instead> {
    let by = agent(caller);
    let (_, world) = world(&input.world)?;
    let area = between(input.from, input.to);
    let area = area.map_err(|refused| words::fault(&shared.texts, &refused))?;
    let corners = [area.min(), area.max()].map(sent);
    let mut copy = clipboard::Copy::new(input.clipboard, Sent::Cuboid { world, corners });
    copy.origin = input.origin;
    copy.mask = input.mask;
    copy.entities = input.entities;
    copy.biomes = input.biomes;
    let id = copy.id.to_u128();
    let give = || orders::copy(shared, &by, copy);
    Err(begin(shared, &by, (id, Whom::default()), held, give))
}

fn load_one(shared: &Arc<Shared>, caller: &Caller<'_>, input: LoadOne) -> Result<Held, Instead> {
    let by = agent(caller);
    let load = clipboard::Load::file(input.clipboard, input.schematic);
    let id = load.id.to_u128();
    let give = || orders::load(shared, &by, load);
    Err(begin(shared, &by, (id, Whom::default()), held, give))
}

fn save(shared: &Arc<Shared>, caller: &Caller<'_>, input: Save) -> Result<Held, Instead> {
    if input.overwrite && !caller.confirmed {
        return Err(Instead::Ask(format!(
            "The schematic “{}” is replaced if it is there. Its old content is lost.",
            input.schematic
        )));
    }
    let by = agent(caller);
    let mut save = clipboard::Save::new(input.clipboard, input.schematic);
    save.overwrite = input.overwrite;
    let id = save.id.to_u128();
    let give = || orders::save(shared, &by, save);
    Err(begin(shared, &by, (id, Whom::default()), held, give))
}

fn schematics(
    shared: &Arc<Shared>,
    caller: &Caller<'_>,
    input: &Named,
) -> Result<Schematics, Instead> {
    let part = input.name.as_deref().unwrap_or_default();
    let found = around(shared, &agent(caller), |around| {
        Ok(around.schematics(part, MOST_SCHEMATICS))
    })?;
    let (schematics, more) = found.map_err(|why| {
        let why = shared.texts.plain(&why);
        Fault::from(Error::msg(why))
    })?;
    Ok(Schematics { schematics, more })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_guide_fits() {
        assert!(GUIDE.chars().count() <= soulkit_api::tools::MOST_GUIDE);
    }

    #[test]
    fn a_step_is_one_thing_and_says_what_is_missing() {
        let step = |fields: serde_json::Value| {
            let data = soulkit_api::tools::json::to_data(fields).unwrap();
            let step = soulkit_api::Value::read(&data, soulkit_api::Unknown::Refused).unwrap();
            match part("minecraft:overworld", step) {
                Ok(BuildPart { making, .. }) => match making {
                    Making::Fill(shape, _) => format!("{} blocks", shape.bounds().volume()),
                    Making::Draw(drawing, legend) => {
                        format!("{} of {legend:?}", drawing.bounds().volume())
                    }
                    Making::Paste(pasting) => format!("{} by {}", pasting.clipboard, pasting.turn),
                },
                Err(Refused::Wrong(field, what)) => format!("{field}: {what}"),
                Err(other) => format!("{other:?}"),
            }
        };
        let (from, to) = ([0, 64, 0], [3, 64, 1]);
        assert_eq!(
            step(json!({"shape": "box", "from": from, "to": to, "pattern": "stone"})),
            "8 blocks"
        );
        assert_eq!(
            step(json!({"shape": "box", "from": from, "pattern": "stone"})),
            "to: a shape needs it"
        );
        let far = [0, 64, 40_000_000];
        assert_eq!(
            step(json!({"shape": "box", "from": from, "to": far, "pattern": "stone"})),
            "to: it is outside of all worlds"
        );
        assert_eq!(
            step(
                json!({"at": from, "layers": [["ab", "a"]], "legend": {"a": "stone", "b": "air"}})
            ),
            "4 of [\"stone\", \"air\"]"
        );
        assert_eq!(
            step(json!({"at": from, "layers": [["ab"]], "legend": {"a": "stone"}})),
            "layers: the letter “b” in layer 0, row 0, counted from 0, is not in the legend"
        );
        assert_eq!(
            step(json!({"clipboard": "house", "at": from, "turn": 90})),
            "house by 90"
        );
        assert_eq!(
            step(json!({"clipboard": "house", "shape": "box"})),
            "shape: a step has either a shape or layers or a clipboard, not two of them"
        );
        assert_eq!(
            step(json!({"shape": "box", "from": from, "to": to, "biome": "desert"})),
            "8 blocks"
        );
        assert_eq!(
            step(json!({"clipboard": "house", "at": from, "biome": "desert"})),
            "biome: only a shape has one"
        );
        assert_eq!(
            step(
                json!({"at": from, "layers": [["a"]], "legend": {"a": "stone"}, "entities": true})
            ),
            "entities: only a clipboard has them"
        );
    }

    #[test]
    fn a_step_for_a_player_needs_what_their_commands_need() {
        let needed = |fields: serde_json::Value| {
            let data = soulkit_api::tools::json::to_data(fields).unwrap();
            let step = soulkit_api::Value::read(&data, soulkit_api::Unknown::Refused).unwrap();
            behalf::needed(&step).collect::<Vec<_>>()
        };
        let walls = json!({"shape": "box", "part": "walls", "pattern": "stone", "replace": "air"});
        let expected = ["souledit.region.walls", "souledit.region.replace"];
        assert_eq!(needed(walls), expected);
        let biome = json!({"shape": "sphere", "biome": "desert"});
        assert_eq!(needed(biome), ["souledit.biome.set"]);
        let paste = json!({"clipboard": "house", "biomes": true});
        assert_eq!(needed(paste), ["souledit.clipboard.paste"]);
    }

    #[test]
    fn builds_of_others_in_a_history_are_not_those_of_an_agent() {
        let bob = Plugin::agent("soulmcp", "bob");
        assert!(is_by(&bob, "soulmcp/bob: a hut"));
        for other in [
            "soulmcp/bobby: a hut",
            "//set stone",
            "soulmcp: soulmcp/bob: a",
            "",
        ] {
            assert!(!is_by(&bob, other), "{other}");
        }
    }

    #[test]
    fn ids_are_read_as_they_are_shown() {
        assert_eq!(read_id(&shown(7)), Some(7));
        assert_eq!(
            read_id("00000000-0000-0000-0000-000000000007"),
            Some(7),
            "as other plugins write them"
        );
        assert_eq!(
            (read_id("7"), read_id("+000000000000000000000000000000f")),
            (None, None)
        );
        assert_eq!(called("soulmcp/Bob: a: b"), "a: b");
    }
}
