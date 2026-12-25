//! Whose places are where, as `SoulGuard` and `SoulPlots` say, and an edit that keeps out of them.
//! Both are asked once before an edit, so it can say afterwards whose blocks it has left out.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use souledit_commands::foreign::shape_of;
use souledit_core::common::pos::{BlockBox, BlockPos, SectionPos};
use souledit_core::common::section::BlockSet;
use souledit_core::common::shape::Shape;
use souledit_core::engine::Allowed;
use souledit_core::owned::Owned;
use souledit_core::world::Entity;
use souledit_world::Protection;
use soulkit_api::{Api, Fault, Function, Page, Reason, Refused, Shape as Sent, record};
use soulkit_server::api::area;
use soulkit_server::sdk::services::{Contract, providers};
use soulkit_server::sdk::{self, Uuid, World};
use soulkit_server::who;

use super::records::Left;

static SOULGUARD: Api = Api::new("soulguard", (1, 2));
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

impl Known {
    /// The places within a box, given in the world with this id. Waits for other plugins: not on a
    /// tick.
    pub fn around(world: &str, within: &BlockBox) -> Result<Self, Fault> {
        let mut places = Vec::new();
        let mut asked = BTreeSet::new();
        for (plugin, all) in [
            (SOULGUARD.name(), regions(world, within)),
            (SOULPLOTS.name(), plots(world, within)),
        ] {
            match all {
                Ok(all) => {
                    asked.insert(plugin);
                    places.extend(all);
                }
                // Nobody knows whose places there are, so nothing is changed.
                Err(Fault::Refused(refused)) if refused.reason == Reason::Closed => {
                    return Err(refused.into());
                }
                // Below it counts as a plugin that cannot say.
                Err(_) => {}
            }
        }
        let others = providers(Contract::Protection);
        let has_more = others.map_or(true, |all| {
            all.iter().any(|one| !asked.contains(one.plugin.as_str()))
        });
        Ok(Self { places, has_more })
    }

    /// Those that belong to somebody.
    pub fn owned(&self) -> impl Iterator<Item = &Place> {
        self.places.iter().filter(|place| place.is_owned)
    }
}

type Asked = Result<Vec<Place>, Fault>;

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
        only: ["area", "parent", "owners", "members"]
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
        for _ in 0..MOST_PARENTS {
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
            owners: names(people),
            shapes: vec![shape.unwrap_or_else(|| Arc::new(*within))],
        });
    }
    Ok(places)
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
        return Ok(Vec::new());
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
        let owners = plot.owners.into_iter().map(|id| {
            let id = id.to_u128();
            who::name(id).unwrap_or_else(|| format!("{id:032x}"))
        });
        places.push(Place {
            kind: "plot",
            name: id,
            owners: owners.collect(),
            is_owned: true,
            shapes: parts
                .into_iter()
                .map(|part| Arc::new(part) as Arc<dyn Shape>)
                .collect(),
        });
    }
    Ok(places)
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
pub struct Keeping {
    owned: Arc<Owned>,
    /// The kind, name and owners for each shape of `owned`.
    of: Arc<[(&'static str, String, Vec<String>)]>,
    others: Option<Protection>,
    /// For a preview: how many blocks would change. None does then.
    would_change: Option<Arc<AtomicU64>>,
}

impl Keeping {
    /// Out of all owned places of `known`, or of none if somebody has allowed them.
    pub fn new(known: &Known, world: World, within: &BlockBox, is_allowed: bool) -> Self {
        let places = known.owned().filter(|_| !is_allowed);
        let shapes = places.flat_map(|place| {
            let Place {
                kind, name, owners, ..
            } = place;
            let shapes = place.shapes.iter();
            shapes.map(move |shape| (Arc::clone(shape), (*kind, name.clone(), owners.clone())))
        });
        let (shapes, of): (Vec<_>, Vec<_>) = shapes.unzip();
        let others = known.has_more && !is_allowed;
        Self {
            owned: Arc::new(Owned::new(shapes, within)),
            of: of.into(),
            others: others.then(|| Protection::of_nobody(world)),
            would_change: None,
        }
    }

    /// Changes nothing and only counts.
    pub fn for_preview(self) -> Self {
        Self {
            would_change: Some(Arc::default()),
            ..self
        }
    }

    /// How many blocks would change, if this is a preview.
    pub fn would_change(&self) -> Option<u64> {
        self.would_change.as_ref().map(|count| count.load(Relaxed))
    }

    /// Whose blocks were left out, each place once.
    pub fn left_out(&self) -> Vec<Left> {
        let mut all: Vec<Left> = Vec::new();
        let counted = self.owned.left_out().zip(self.of.iter());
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
        all
    }
}

impl Allowed for Keeping {
    fn retain(&self, at: SectionPos, set: &mut BlockSet) {
        self.owned.retain(at, set);
        if let Some(others) = self.others.filter(|_| !set.is_empty()) {
            others.retain(at, set);
        }
        if let Some(count) = &self.would_change {
            count.fetch_add(set.count().into(), Relaxed);
            *set = BlockSet::EMPTY;
        }
    }

    fn may_remove(&self, entity: &Entity) -> bool {
        self.would_change.is_none() && self.others.is_none_or(|others| others.may_remove(entity))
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
