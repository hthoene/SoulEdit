//! Whose places are where, as `SoulGuard` and `SoulPlots` say, and an edit that keeps out of them.
//! Both are asked once before an edit, so it can say afterwards whose blocks it has left out.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use souledit_commands::foreign::shape_of;
use souledit_core::common::pos::{BlockBox, BlockPos, SectionPos};
use souledit_core::common::section::BlockSet;
use souledit_core::common::shape::Shape;
use souledit_core::engine::Allowed;
use souledit_core::owned::Owned;
use souledit_core::world::Entity;
use souledit_world::Protection;
use soulkit_api::tools::{self, Caller};
use soulkit_api::{Api, Fault, Function, Page, Reason, Refused, Shape as Sent, record};
use soulkit_server::api::area;
use soulkit_server::sdk::services::{Contract, providers};
use soulkit_server::sdk::{self, Uuid, World};
use soulkit_server::who;

use super::behalf;
use super::records::Left;

pub static SOULGUARD: Api = Api::new("soulguard", (1, 2));
static SOULPLOTS: Api = Api::new("soulplots", (1, 2));

const REGIONS: Function<Regions, Page<Region>> = Function::restricted("regions.list", "");
const REGION: Function<Which, Region> = Function::restricted("region.get", "");
const AREAS: Function<(), Areas> = Function::restricted("areas.list", "");
const AT: Function<At, Places> = Function::open("plots.at", "");
const PLOT: Function<Meant, Plot> = Function::restricted("plot.get", "");

/// Regions an answer brings.
const AT_ONCE: u32 = 1_000;
/// Ancestors of a region that are looked at.
const MOST_PARENTS: usize = 100;
/// Places one call asks about, and all calls for an edit.
const MOST_PLACES: usize = 1_000;
const MOST_ASKED: usize = 100_000;
/// Plots that are asked for one by one.
const MOST_PLOTS: usize = 1_000;
/// Parts of a merged plot between which the former road is looked for.
const MOST_PARTS: usize = 100;

record! {
    /// Which regions `SoulGuard` lists.
    struct Regions {
        /// The id of the world.
        world: String,
        /// Where.
        area: Sent,
        /// Go on behind this one.
        after: Option<String>,
        /// How many.
        count: u32,
        /// Only these parts.
        only: Vec<String>,
    }
}

record! {
    /// A region of `SoulGuard`.
    struct Region {
        /// Its name.
        name: String,
        /// Its blocks.
        area: Option<Sent>,
        /// The name of its parent.
        parent: Option<String>,
        /// Its owners.
        owners: Vec<String> = Vec::new(),
        /// Its other members.
        members: Vec<String> = Vec::new(),
        /// The flags it sets itself.
        flags: BTreeMap<String, String> = BTreeMap::new(),
    }
}

record! {
    /// One region.
    struct Which {
        /// The id of the world.
        world: String,
        /// Its name.
        name: String,
    }
}

record! {
    /// The areas of `SoulPlots`.
    struct Areas {
        /// All of them.
        areas: Vec<PlotArea>,
    }
}

record! {
    /// An area with plots.
    struct PlotArea {
        /// Its name.
        area: String,
        /// The id of its world.
        world_id: Option<String>,
        /// Blocks of a plot in x.
        size_x: u32,
        /// Blocks of a plot in z.
        size_z: u32,
        /// Blocks of the road between two plots.
        road: u32,
        /// Whether its plots are known.
        open: bool,
    }
}

record! {
    /// Which places are asked about.
    struct At {
        /// The id of the world.
        world: String,
        /// The blocks.
        places: Vec<sdk::BlockPos>,
    }
}

record! {
    /// What is there.
    struct Places {
        /// For each block.
        places: Vec<Option<On>>,
    }
}

record! {
    /// A place in an area.
    struct On {
        /// The name of the area.
        area: String,
        /// The id of the plot.
        plot: Option<String>,
        /// Whether it belongs to somebody.
        owned: bool,
    }
}

record! {
    /// One plot.
    struct Meant {
        /// The name of its area.
        area: String,
        /// Its id.
        plot: String,
    }
}

record! {
    /// A plot of `SoulPlots`.
    struct Plot {
        /// The blocks of each part.
        boxes: Vec<Ground>,
        /// Its owners.
        owners: Vec<Uuid>,
        /// Who can always build, `*` for everybody.
        trusted: Vec<String> = Vec::new(),
    }
}

record! {
    /// The blocks of a part of a plot.
    struct Ground {
        /// The lowest x.
        min_x: i32,
        /// The lowest z.
        min_z: i32,
        /// The highest x.
        max_x: i32,
        /// The highest z.
        max_z: i32,
    }
}

/// A region or plot.
#[derive(Clone, Debug)]
pub struct Place {
    /// `region` or `plot`.
    pub kind: &'static str,
    /// Its name.
    pub name: String,
    /// Whose it is, by their names; empty for the server.
    pub owners: Vec<String>,
    /// Whether somebody has it, so that edits keep out.
    pub is_owned: bool,
    /// Whether everybody may build there.
    is_open: bool,
    /// Who can always build there, as the plugin writes them.
    people: Vec<String>,
    /// Its blocks; those of a merged plot in several parts.
    shapes: Vec<Arc<dyn Shape>>,
}

/// The places in a box.
#[derive(Clone, Debug)]
pub struct Known {
    /// Those that say whose they are.
    pub places: Vec<Place>,
    /// Whether more is protected, by plugins that cannot say whose it is. They are asked during the
    /// edit.
    pub has_more: bool,
}

impl Place {
    /// The box around it.
    pub fn bounds(&self) -> Option<BlockBox> {
        let boxes = self.shapes.iter().map(|shape| shape.bounds());
        boxes.reduce(|all, one| all.union(&one))
    }

    /// Whether a player can always build there by themself, not as one of a group.
    pub fn is_of(&self, player: Uuid) -> bool {
        let id = player.to_u128();
        let name = who::name(id);
        self.people.iter().any(|person| {
            if person == "*" {
                return true;
            }
            match (person.strip_prefix("n:"), &name) {
                (Some(known), Some(name)) => known.eq_ignore_ascii_case(name),
                (Some(_), None) => false,
                (None, _) => u128::from_str_radix(&person.replace('-', ""), 16) == Ok(id),
            }
        })
    }

    /// Whose it is, in a sentence.
    pub fn whose(&self) -> String {
        whose(self.kind, &self.name, &self.owners)
    }
}

/// `the region farm of Kim, Alex`.
fn whose(kind: &str, name: &str, owners: &[String]) -> String {
    let more = owners.len().saturating_sub(3);
    let first: Vec<_> = owners.iter().take(3).map(String::as_str).collect();
    let owners = match (first.is_empty(), more) {
        (true, _) => "the server".to_owned(),
        (false, 0) => first.join(", "),
        (false, more) => format!("{} and {more} more", first.join(", ")),
    };
    format!("the {kind} {name} of {owners}")
}

/// What the places are asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    /// To show them.
    Look,
    /// To keep an agent out of what belongs to somebody.
    Agent,
    /// To let an agent do what a player may.
    Player,
}

/// Whether everybody may build in all of these places, such as those that only greet players. Around
/// plots there are roads as well, so none is not enough.
fn is_open(places: &[Place]) -> bool {
    !places.is_empty() && places.iter().all(|place| place.is_open)
}

impl Need {
    /// To change something for this player, or for nobody.
    pub const fn change(player: Option<Uuid>) -> Self {
        match player {
            Some(_) => Self::Player,
            None => Self::Agent,
        }
    }

    /// Whether nothing may be changed, since a plugin does not say enough: its answer is this one,
    /// and it `protects` if it tells the server what players may do.
    fn refuse(self, plugin: &str, answer: &Asked, protects: bool) -> Result<(), Refused> {
        if self == Self::Look || protects {
            return Ok(());
        }
        let text = match answer {
            Ok(Some(places)) if self == Self::Player && !is_open(places) => format!(
                "{plugin} protects places here, but does not tell the server what a player may \
                 change. As a WASM plugin it needs /wasm grant {plugin} services.provide"
            ),
            Err(fault @ Fault::Failed(_)) => format!(
                "{plugin} does not say whose places are here ({fault}). If SoulEdit is a WASM plugin, \
                 it needs /wasm grant souledit plugins.call.{plugin}"
            ),
            _ => return Ok(()),
        };
        Err(Refused::new(Reason::Closed, text))
    }
}

impl Known {
    /// The places within a box, given in the world with this id. Waits for other plugins: not on a
    /// tick.
    pub fn around(world: &str, within: &BlockBox, need: Need) -> Result<Self, Fault> {
        let mut places = Vec::new();
        let mut asked = BTreeSet::new();
        let all = [
            (SOULGUARD.name(), regions(world, within)),
            (SOULPLOTS.name(), plots(world, within)),
        ];
        let others = providers(Contract::Protection);
        let mut has_more = others.is_err();
        let others = others.unwrap_or_default();
        for (plugin, all) in all {
            let protects = others.iter().any(|one| one.plugin == plugin);
            need.refuse(plugin, &all, protects)?;
            match all {
                Ok(all) => {
                    asked.insert(plugin);
                    places.extend(all.into_iter().flatten());
                }
                // Nobody knows whose places there are, so nothing is changed.
                Err(Fault::Refused(refused)) if refused.reason == Reason::Closed => {
                    return Err(refused.into());
                }
                Err(Fault::Missing(_)) => {}
                // It is there and cannot say.
                Err(_) => has_more = true,
            }
        }
        has_more |= others
            .iter()
            .any(|one| !asked.contains(one.plugin.as_str()));
        Ok(Self { places, has_more })
    }

    /// Those that belong to somebody.
    pub fn owned(&self) -> impl Iterator<Item = &Place> {
        self.places.iter().filter(|place| place.is_owned)
    }
}

/// What a plugin says; `None` if it has nothing there.
type Asked = Result<Option<Vec<Place>>, Fault>;

fn regions(world: &str, within: &BlockBox) -> Asked {
    let [min, max] = [within.min(), within.max()].map(sent);
    let mut request = Regions {
        world: world.to_owned(),
        area: Sent::Cuboid {
            world: world.to_owned(),
            corners: [min, max],
        },
        after: None,
        count: AT_ONCE,
        only: ["area", "parent", "owners", "members", "flags"]
            .map(str::to_owned)
            .to_vec(),
    };
    let mut all = Vec::new();
    loop {
        let page = SOULGUARD.call_from_thread(&REGIONS, request.clone())?;
        all.extend(page.entries);
        match page.next {
            Some(next) => request.after = Some(next),
            None => break,
        }
    }
    let mut known: HashMap<String, Region> = all
        .iter()
        .map(|region| (region.name.to_lowercase(), region.clone()))
        .collect();
    let mut places = Vec::new();
    for region in all {
        let Some(area) = &region.area else {
            continue;
        };
        let mut people = Vec::new();
        let mut one = region.clone();
        let mut passthrough = None;
        for _ in 0..MOST_PARENTS {
            passthrough = passthrough.or_else(|| one.flags.remove("passthrough"));
            people.append(&mut one.owners);
            people.append(&mut one.members);
            let Some(parent) = one.parent else { break };
            let key = parent.to_lowercase();
            if !known.contains_key(&key) {
                let which = Which {
                    world: world.to_owned(),
                    name: parent,
                };
                known.insert(key.clone(), SOULGUARD.call_from_thread(&REGION, which)?);
            }
            let Some(parent) = known.get(&key) else { break };
            one = parent.clone();
        }
        // What this version does not know might be anywhere.
        let shape = self::area(area).and_then(|(world, area)| shape_of(world, area).ok());
        places.push(Place {
            kind: "region",
            name: region.name,
            is_owned: !people.is_empty(),
            is_open: passthrough.is_some_and(|value| value == "allow"),
            people: people.clone(),
            owners: names(people),
            shapes: vec![shape.unwrap_or_else(|| Arc::new(*within))],
        });
    }
    Ok((!places.is_empty()).then_some(places))
}

/// Names of people as `SoulGuard` writes them, each once.
fn names(people: Vec<String>) -> Vec<String> {
    let mut names = Vec::new();
    for person in people {
        let name = match person.split_once(':') {
            Some(("n", name)) => name.to_owned(),
            Some(("g", group)) => format!("the group {group}"),
            _ => {
                let id = u128::from_str_radix(&person.replace('-', ""), 16);
                id.ok().and_then(who::name).unwrap_or(person)
            }
        };
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

fn plots(world: &str, within: &BlockBox) -> Asked {
    let areas = SOULPLOTS.call_from_thread(&AREAS, ())?.areas;
    let here = |area: &PlotArea| area.world_id.as_deref() == Some(world);
    let areas: BTreeMap<_, _> = (areas.into_iter().filter(here))
        .map(|area| (area.area.clone(), area))
        .collect();
    if areas.is_empty() {
        return Ok(None);
    }
    if areas.values().any(|area| !area.open) {
        let text = "SoulPlots does not know the plots of this world yet";
        return Err(Refused::new(Reason::Closed, text).into());
    }
    // So close to each other that no plot lies between them.
    let smallest = |side: fn(&PlotArea) -> u32| {
        let side = areas.values().map(side).min().unwrap_or(1).max(1);
        usize::try_from(side).unwrap_or(1)
    };
    let (min, max) = (within.min(), within.max());
    let points = |from: i32, to: i32, step: usize| (from..=to).step_by(step).chain([to]);
    let xs = || points(min.x, max.x, smallest(|area| area.size_x));
    let zs = || points(min.z, max.z, smallest(|area| area.size_z));
    let many = || Refused::new(Reason::Limit, "there are too many plots");
    if xs().count().saturating_mul(zs().count()) > MOST_ASKED {
        return Err(many().into());
    }
    let y = min.y;
    let all = xs().flat_map(|x| zs().map(move |z| sdk::BlockPos { x, y, z }));
    let all: Vec<_> = all.collect();
    let mut found = BTreeSet::new();
    for places in all.chunks(MOST_PLACES) {
        let at = At {
            world: world.to_owned(),
            places: places.to_vec(),
        };
        let there = SOULPLOTS.call_from_thread(&AT, at)?.places.into_iter();
        let owned = there.flatten().filter(|on| on.owned);
        found.extend(owned.filter_map(|on| Some((on.area, on.plot?))));
        if found.len() > MOST_PLOTS {
            return Err(many().into());
        }
    }
    let mut places = Vec::new();
    for (area, id) in found {
        let road = areas.get(&area).map_or(0, |area| area.road);
        let meant = Meant {
            area,
            plot: id.clone(),
        };
        let plot = SOULPLOTS.call_from_thread(&PLOT, meant)?;
        let ground = |ground: &Ground| {
            BlockBox::new(
                BlockPos::new(ground.min_x, i32::MIN / 2, ground.min_z),
                BlockPos::new(ground.max_x, i32::MAX / 2, ground.max_z),
            )
        };
        let parts = joined(plot.boxes.iter().map(ground).collect(), road);
        let people = plot
            .owners
            .iter()
            .map(|id| format!("{:032x}", id.to_u128()));
        let people = people.chain(plot.trusted).collect();
        let owners = plot.owners.into_iter().map(|id| {
            let id = id.to_u128();
            who::name(id).unwrap_or_else(|| format!("{id:032x}"))
        });
        places.push(Place {
            kind: "plot",
            name: id,
            owners: owners.collect(),
            is_owned: true,
            is_open: false,
            people,
            shapes: parts
                .into_iter()
                .map(|part| Arc::new(part) as Arc<dyn Shape>)
                .collect(),
        });
    }
    Ok(Some(places))
}

/// The parts of a merged plot with the former road between those that lie side by side.
fn joined(parts: Vec<BlockBox>, road: u32) -> Vec<BlockBox> {
    if parts.len() > MOST_PARTS {
        // Rather too much than too little.
        return parts
            .into_iter()
            .reduce(|all, one| all.union(&one))
            .into_iter()
            .collect();
    }
    let reach = road.min(1_000) + 1;
    let mut all = parts.clone();
    for (number, one) in parts.iter().enumerate() {
        let near = one.grown(reach);
        let next = parts.iter().skip(number + 1);
        let next = next.filter(|next| near.intersection(next).is_some());
        all.extend(next.map(|next| one.union(next)));
    }
    all
}

const fn sent(BlockPos { x, y, z }: BlockPos) -> sdk::BlockPos {
    sdk::BlockPos { x, y, z }
}

/// Keeps an edit out of the places of others and counts what it leaves out.
#[derive(Clone, Debug)]
pub struct Keeping(Arc<State>);

#[derive(Debug)]
struct State {
    world: World,
    /// The id of the world.
    name: String,
    within: BlockBox,
    /// Where the agent may build at all.
    area: Option<BlockBox>,
    /// Blocks left out because they lie outside of that.
    outside: AtomicU64,
    /// For whom the agent builds.
    player: Option<Uuid>,
    /// Whether a person has allowed all places.
    is_allowed: bool,
    /// Which places there are. The last one counts, the others have counted what they left out.
    places: Mutex<Vec<Arc<Kept>>>,
    /// For a preview: how many blocks would change. None does then.
    would_change: Option<AtomicU64>,
}

/// Which places there are at a moment.
#[derive(Debug)]
struct Kept {
    owned: Owned,
    /// The kind, name and owners for each shape of `owned`.
    of: Vec<(&'static str, String, Vec<String>)>,
    /// Asked block by block.
    others: Option<Protection>,
    of_player: Option<OfPlayer>,
    /// Nobody knows whose places there are, so nothing may change.
    is_closed: bool,
}

/// What holds for a player.
#[derive(Debug)]
struct OfPlayer {
    /// What they may change; everything without a plugin that protects.
    own: Option<Protection>,
    /// If they pass what is protected as an operator does: what a stranger may change, and the places
    /// where they can build by themself.
    strictly: Option<(Protection, Owned)>,
}

impl Kept {
    fn new(state: &State, known: &Known) -> Self {
        let player = state.player;
        let passes = player.is_some_and(|player| behalf::passes(player, &state.name));
        let is_mine = |place: &&Place| player.is_some_and(|player| place.is_of(player));
        let leaves = |place: &&Place| match player {
            // The protection of the player decides, these only say whose it was.
            Some(_) => !is_mine(place),
            None => place.is_owned && !state.is_allowed,
        };
        let shapes = |place: &Place| place.shapes.clone();
        let (mut all, mut of) = (Vec::new(), Vec::new());
        for place in known.places.iter().filter(leaves) {
            let about = (place.kind, place.name.clone(), place.owners.clone());
            of.extend(place.shapes.iter().map(|_| about.clone()));
            all.extend(shapes(place));
        }
        let mine = known.places.iter().filter(is_mine).flat_map(shapes);
        let nobody = Protection::of_nobody(state.world);
        Self {
            owned: Owned::new(all, &state.within),
            of,
            others: (player.is_none() && known.has_more && !state.is_allowed).then_some(nobody),
            of_player: player.map(|player| OfPlayer {
                own: Protection::of(player, state.world),
                strictly: passes.then(|| (nobody, Owned::new(mine, &state.within))),
            }),
            is_closed: false,
        }
    }

    fn closed() -> Self {
        Self {
            owned: Owned::default(),
            of: Vec::new(),
            others: None,
            of_player: None,
            is_closed: true,
        }
    }

    fn retain(&self, at: SectionPos, set: &mut BlockSet) {
        if self.is_closed {
            *set = BlockSet::EMPTY;
            return;
        }
        let Some(of_player) = &self.of_player else {
            self.owned.retain(at, set);
            if let Some(others) = self.others.filter(|_| !set.is_empty()) {
                others.retain(at, set);
            }
            return;
        };
        let mut left_out = set.clone();
        if let Some(own) = of_player.own {
            own.retain(at, set);
        }
        if let Some((nobody, mine)) = &of_player.strictly
            && !set.is_empty()
        {
            let mut free = set.clone();
            nobody.retain(at, &mut free);
            *set = allowed_as_member(&self.owned, mine, at, (set, free));
        }
        left_out.subtract(set);
        if !left_out.is_empty() {
            self.owned.retain(at, &mut left_out);
        }
    }

    fn may_remove(&self, entity: &Entity) -> bool {
        let Some(of_player) = &self.of_player else {
            return !self.is_closed && self.others.is_none_or(|others| others.may_remove(entity));
        };
        let is_free = |(nobody, mine): &(Protection, Owned)| {
            if nobody.may_remove(entity) {
                return true;
            }
            let (at, mut one) = (entity.block(), BlockSet::EMPTY);
            one.insert(at.index());
            let one = allowed_as_member(&self.owned, mine, at.section(), (&one, BlockSet::EMPTY));
            !one.is_empty()
        };
        of_player.own.is_none_or(|own| own.may_remove(entity))
            && of_player.strictly.as_ref().is_none_or(is_free)
    }

    /// Whether the same places are there.
    fn is_like(&self, other: &Self) -> bool {
        let rights = |one: &Self| {
            let of_player = one.of_player.as_ref();
            let own = of_player.map(|of| (of.own.is_some(), of.strictly.is_some()));
            (one.is_closed, one.others.is_some(), own)
        };
        let mine = |one: &Self| {
            let strictly = one.of_player.as_ref()?.strictly.as_ref();
            strictly.map(|(_, mine)| mine.bounds())
        };
        rights(self) == rights(other)
            && self.of == other.of
            && self.owned.bounds() == other.owned.bounds()
            && mine(self) == mine(other)
    }
}

/// Of what a player may change: what everybody may, and what lies in places of their own and in no
/// other one.
fn allowed_as_member(
    others: &Owned,
    mine: &Owned,
    at: SectionPos,
    (all, free): (&BlockSet, BlockSet),
) -> BlockSet {
    let mut inside = all.clone();
    inside.subtract(&free);
    if inside.is_empty() {
        return free;
    }
    let mut outside = inside.clone();
    mine.leave(at, &mut outside);
    inside.subtract(&outside);
    others.leave(at, &mut inside);
    let mut allowed = free;
    allowed.unite(&inside);
    allowed
}

impl Keeping {
    /// Out of all owned places of `known`, or of none if somebody has allowed them. For a player only
    /// what they may change themself counts.
    pub fn new(
        known: &Known,
        (world, name): (World, &str),
        within: &BlockBox,
        caller: &Caller<'_>,
        is_allowed: bool,
    ) -> Self {
        let state = State {
            world,
            name: name.to_owned(),
            within: *within,
            area: caller.area.as_ref().map(area_of),
            outside: AtomicU64::new(0),
            player: caller.player,
            is_allowed: is_allowed && caller.player.is_none(),
            places: Mutex::default(),
            would_change: caller.preview.then(AtomicU64::default),
        };
        let kept = Kept::new(&state, known);
        state.all().push(Arc::new(kept));
        Self(Arc::new(state))
    }

    /// Looks again whose places are there, for one may have been claimed since. Waits for other
    /// plugins: not on a tick.
    pub fn refresh(&self) {
        let state = &self.0;
        if state.is_allowed {
            return;
        }
        let need = Need::change(state.player);
        let known = Known::around(&state.name, &state.within, need);
        let now = known.map_or_else(|_| Kept::closed(), |known| Kept::new(state, &known));
        let mut all = state.all();
        if all.last().is_none_or(|last| !last.is_like(&now)) {
            all.push(Arc::new(now));
        }
    }

    /// How many blocks would change, if this is a preview.
    pub fn would_change(&self) -> Option<u64> {
        self.0
            .would_change
            .as_ref()
            .map(|count| count.load(Relaxed))
    }

    /// How many blocks were left out because they lie outside of the area of the agent.
    pub fn outside(&self) -> u64 {
        self.0.outside.load(Relaxed)
    }

    /// Whose blocks were left out, each place once.
    pub fn left_out(&self) -> Vec<Left> {
        let mut all: Vec<Left> = Vec::new();
        for kept in &*self.0.all() {
            let counted = kept.owned.left_out().zip(&kept.of);
            for (blocks, (kind, name, owners)) in counted.filter(|&(blocks, _)| blocks > 0) {
                let known = all
                    .iter_mut()
                    .find(|left| left.kind == *kind && left.name == *name);
                match known {
                    Some(left) => left.blocks += blocks,
                    None => all.push(Left {
                        kind: (*kind).to_owned(),
                        name: name.clone(),
                        owners: owners.clone(),
                        blocks,
                    }),
                }
            }
        }
        all
    }
}

impl State {
    fn all(&self) -> MutexGuard<'_, Vec<Arc<Kept>>> {
        self.places.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn now(&self) -> Option<Arc<Kept>> {
        self.all().last().cloned()
    }
}

/// The area a call is bound to.
pub fn area_of(area: &tools::Area) -> BlockBox {
    let [from, to] = [area.from, area.to].map(super::words::block);
    BlockBox::new(from, to)
}

impl Allowed for Keeping {
    fn retain(&self, at: SectionPos, set: &mut BlockSet) {
        let state = &self.0;
        if let Some(area) = &state.area {
            let before = set.count();
            set.intersect(&BlockSet::from_box(at, area));
            let outside = before - set.count();
            state.outside.fetch_add(outside.into(), Relaxed);
        }
        if set.is_empty() {
            return;
        }
        match state.now() {
            Some(kept) => kept.retain(at, set),
            None => *set = BlockSet::EMPTY,
        }
        if let Some(count) = &state.would_change {
            count.fetch_add(set.count().into(), Relaxed);
            *set = BlockSet::EMPTY;
        }
    }

    fn may_remove(&self, entity: &Entity) -> bool {
        let state = &self.0;
        state.would_change.is_none() && state.now().is_some_and(|kept| kept.may_remove(entity))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_former_road_belongs_to_a_merged_plot() {
        let part = |x: i32, z: i32| {
            BlockBox::new(BlockPos::new(x, 0, z), BlockPos::new(x + 31, 255, z + 31))
        };
        let all = joined(vec![part(0, 0), part(39, 0), part(78, 78)], 7);
        let has = |x, z| all.iter().any(|one| one.contains(BlockPos::new(x, 60, z)));
        assert!(has(0, 0) && has(35, 20) && has(100, 100));
        assert!(!has(35, 40) && !has(74, 74));
    }

    #[test]
    fn a_plugin_that_does_not_say_enough_stops_every_change() {
        let refused = |need: Need, answer: &Asked, protects| {
            let refused = need.refuse("soulguard", answer, protects);
            refused.err().map(|refused| refused.to_string())
        };
        let has = |refused: Option<String>, grant| refused.is_some_and(|text| text.contains(grant));
        let place = |is_open| Place {
            kind: "region",
            name: "farm".to_owned(),
            owners: Vec::new(),
            is_owned: false,
            is_open,
            people: Vec::new(),
            shapes: Vec::new(),
        };
        let there = Ok(Some(vec![place(true), place(false)]));
        // Nobody has a plot there, and yet nobody may build.
        let plots = Ok(Some(Vec::new()));
        assert!(refused(Need::Player, &plots, false).is_some());
        let grant = "/wasm grant soulguard services.provide";
        assert!(has(refused(Need::Player, &there, false), grant));
        assert_eq!(refused(Need::Player, &there, true), None);
        assert_eq!(refused(Need::Player, &Ok(None), false), None);
        assert_eq!(
            refused(Need::Player, &Ok(Some(vec![place(true)])), false),
            None
        );
        assert_eq!(refused(Need::Agent, &there, false), None);
        let denied = Err(Fault::Failed(sdk::Error::msg("it was not granted")));
        let grant = "/wasm grant souledit plugins.call.soulguard";
        for need in [Need::Agent, Need::Player] {
            assert!(has(refused(need, &denied, false), grant));
            assert_eq!(refused(need, &denied, true), None);
            assert_eq!(
                refused(need, &Err(Fault::Missing(String::new())), false),
                None
            );
        }
        assert_eq!(refused(Need::Look, &denied, false), None);
    }

    #[test]
    fn owners_are_named_in_a_sentence() {
        let names = |names: &[&str]| -> Vec<String> { names.iter().map(|&n| n.into()).collect() };
        assert_eq!(whose("plot", "1;2", &[]), "the plot 1;2 of the server");
        let four = names(&["Kim", "Alex", "Bo", "Lee"]);
        assert_eq!(
            whose("region", "farm", &four),
            "the region farm of Kim, Alex, Bo and 1 more"
        );
        assert_eq!(
            super::names(names(&["n:Kim", "g:admins", "n:Kim"])),
            ["Kim", "the group admins"]
        );
    }
}

/// More of whose places are where, with places made up.
#[cfg(test)]
mod member_tests {
    use super::*;

    #[test]
    fn an_operator_is_a_stranger_but_in_their_own_places() {
        let area = |min: i32, max: i32| {
            let [min, max] = [min, max].map(|x| BlockPos::new(x, 0, 0));
            Arc::new(BlockBox::new(min, max)) as Arc<dyn Shape>
        };
        let within = BlockBox::new(BlockPos::new(0, 0, 0), BlockPos::new(15, 0, 0));
        let at = SectionPos::new(0, 0, 0);
        let row = |from: i32, to: i32| {
            let [from, to] = [from, to].map(|x| BlockPos::new(x, 0, 0));
            BlockSet::from_box(at, &BlockBox::new(from, to))
        };
        // Their house, a shop of somebody else in it, and a stranger's plot beside it.
        let mine = Owned::new([area(2, 9)], &within);
        let others = Owned::new([area(8, 9), area(12, 15)], &within);
        let free = row(0, 1);
        let allowed = allowed_as_member(&others, &mine, at, (&row(0, 15), free));
        assert_eq!(allowed.count(), 8);
        assert!((0..8).all(|x| allowed.contains(BlockPos::new(x, 0, 0).index())));
        assert_eq!(others.left_out().sum::<u64>(), 0, "it is counted only once");
    }

    #[test]
    fn only_people_named_by_themselves_have_a_place() {
        let place = |people: &[&str]| Place {
            kind: "region",
            name: "farm".to_owned(),
            owners: Vec::new(),
            is_owned: true,
            is_open: false,
            people: people.iter().map(|&one| one.to_owned()).collect(),
            shapes: Vec::new(),
        };
        let id = "00000000-0000-0000-0000-0000000000ab";
        let is_of = |people: &[&str]| place(people).is_of(Uuid::from_u128(0xab));
        assert!(is_of(&["g:admins", id]) && is_of(&["*"]));
        assert!(!is_of(&[]) && !is_of(&["g:admins"]) && !is_of(&["g:00ab", "n:ab"]));
    }
}
