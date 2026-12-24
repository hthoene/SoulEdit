//! The kinds of trees players can name.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use souledit_core::common::context::Context;
use souledit_core::common::pos::BlockPos;
use souledit_core::common::shape::Shape;
use souledit_core::common::state::{Fact, StateSet, StateTable};
use souledit_core::engine::End;
use souledit_core::op::{Forest, Operation, TREE_AREA, TreePlanner, TreeSite};
use soulkit::command::{Caller, Fault, Kind, Offers};
use soulkit::config::{Rule, Text, Value};
use soulkit::message::Message;

use crate::blocks::named_states;
use crate::edit::{Region, finished, grouped};
use crate::{Answer, Call, Outcome, SoulEdit, Tell};

/// What a tree grows on, by tags of the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ground {
    /// What saplings grow on.
    Soil,
    /// Also clay, and under water.
    Swamp,
    /// Soil and clay.
    Azalea,
    /// What huge mushrooms grow on.
    Mushroom,
    /// What huge fungi grow on.
    Fungus,
    /// What chorus grows on.
    End,
    /// Any of these.
    Any,
}

/// The kinds of the game: names, the features one of which is chosen, and what they grow on.
type Named = (&'static [&'static str], &'static [&'static str], Ground);

const KINDS: &[Named] = &[
    (&["oak"], &["oak"], Ground::Soil),
    (&["bigoak"], &["fancy_oak"], Ground::Soil),
    (&["swamp"], &["swamp_oak"], Ground::Soil),
    (&["birch"], &["birch"], Ground::Soil),
    (&["tallbirch"], &["super_birch_bees_0002"], Ground::Soil),
    (&["spruce", "redwood"], &["spruce"], Ground::Soil),
    (&["pine"], &["pine"], Ground::Soil),
    (&["tallspruce", "tallredwood"], &["mega_pine"], Ground::Soil),
    (
        &["megaspruce", "megaredwood"],
        &["mega_spruce"],
        Ground::Soil,
    ),
    (&["jungle"], &["mega_jungle_tree"], Ground::Soil),
    (&["smalljungle"], &["jungle_tree"], Ground::Soil),
    (&["junglebush"], &["jungle_bush"], Ground::Soil),
    (&["acacia"], &["acacia"], Ground::Soil),
    (&["darkoak"], &["dark_oak"], Ground::Soil),
    (&["paleoak"], &["pale_oak"], Ground::Soil),
    (&["cherry"], &["cherry"], Ground::Soil),
    (&["mangrove"], &["mangrove"], Ground::Swamp),
    (&["tallmangrove"], &["tall_mangrove"], Ground::Swamp),
    (&["azalea"], &["azalea_tree"], Ground::Azalea),
    (&["redmushroom"], &["huge_red_mushroom"], Ground::Mushroom),
    (
        &["brownmushroom"],
        &["huge_brown_mushroom"],
        Ground::Mushroom,
    ),
    (&["crimson"], &["crimson_fungus_planted"], Ground::Fungus),
    (&["warped"], &["warped_fungus_planted"], Ground::Fungus),
    (&["chorus"], &["chorus_plant"], Ground::End),
    (
        &["randspruce"],
        &["spruce", "pine", "mega_pine", "mega_spruce"],
        Ground::Soil,
    ),
    (
        &["randbirch"],
        &["birch", "super_birch_bees_0002"],
        Ground::Soil,
    ),
    (
        &["random"],
        &[
            "oak",
            "fancy_oak",
            "swamp_oak",
            "birch",
            "super_birch_bees_0002",
            "spruce",
            "pine",
            "mega_pine",
            "mega_spruce",
            "mega_jungle_tree",
            "jungle_tree",
            "jungle_bush",
            "acacia",
            "dark_oak",
            "pale_oak",
            "cherry",
        ],
        Ground::Soil,
    ),
];

/// A kind of tree by one of the names above, or any other by its id.
#[derive(Clone, Copy, Debug)]
pub struct OneTree;

/// What a name stands for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tree {
    /// The ids of the features one of which is chosen.
    pub features: Vec<Box<str>>,
    /// Whether nobody knows yet if there is such a feature.
    pub is_foreign: bool,
    ground: Ground,
}

impl Ground {
    const fn tags(self) -> &'static [&'static str] {
        match self {
            Self::Soil => &["supports_vegetation"],
            Self::Swamp => &["supports_mangrove_propagule"],
            Self::Azalea => &["supports_azalea"],
            Self::Mushroom => &[
                "huge_red_mushroom_can_place_on",
                "huge_brown_mushroom_can_place_on",
            ],
            Self::Fungus => &["supports_crimson_fungus", "supports_warped_fungus"],
            Self::End => &["supports_chorus_plant"],
            Self::Any => &[
                "supports_vegetation",
                "supports_mangrove_propagule",
                "supports_azalea",
                "huge_red_mushroom_can_place_on",
                "huge_brown_mushroom_can_place_on",
                "supports_crimson_fungus",
                "supports_warped_fungus",
                "supports_chorus_plant",
            ],
        }
    }
}

impl Tree {
    /// What it grows on.
    fn ground(&self, table: &StateTable) -> StateSet {
        let mut ground = StateSet::new();
        for tag in self.ground.tags() {
            ground.unite(&tagged(table, tag));
        }
        ground
    }

    /// What must not be right above the ground.
    fn blocked(&self, table: &StateTable) -> StateSet {
        let mut blocked = table.with_fact(Fact::Solid).clone();
        if !matches!(self.ground, Ground::Swamp | Ground::Any) {
            blocked.unite(table.with_fact(Fact::Liquid));
        }
        blocked
    }
}

impl Tree {
    /// Such trees on a share of the ground in a shape, from 0 to 100. Fails if the server knows no
    /// tree with the id a player has typed; it is tried out at `at`.
    pub fn forest(
        self,
        shape: Arc<dyn Shape>,
        density: f64,
        at: BlockPos,
        context: &Context,
        planner: Option<Arc<dyn TreePlanner>>,
    ) -> Result<Forest, Message> {
        let planner = planner.ok_or_else(|| Message::new("common.starting"))?;
        self.check(&*planner, at)?;
        let states = &context.states;
        Ok(Forest {
            shape,
            density,
            ground: self.ground(states),
            blocked: self.blocked(states),
            kinds: self.features,
            loose: loose(states),
            planner,
            random: context.random(),
            grown: Arc::default(),
        })
    }

    /// Lets trees grow in a region: `density` of 100 columns get one. Tells how many there are.
    pub fn plant(self, call: &Call<'_>, mut region: Region, density: f64) -> Answer {
        let at = region.shape.bounds().min();
        let shape = Arc::clone(&region.shape);
        let forest = self.forest(shape, density, at, call.context()?, call.host.trees())?;
        let grown = Arc::clone(&forest.grown);
        let operation = Operation::placement(forest);
        region.shape = Arc::new(operation.bounds());
        call.may_wait(call.sender)?;
        let mut edit = call.new_edit(region, operation)?;
        let (outside, is_recorded) = (edit.outside, edit.recording.is_some());
        edit.tell = Some(Tell::new(move |summary| {
            let mut lines = finished(summary, outside, is_recorded);
            // An edit that ended early may have planned more trees than it has set.
            if summary.end == End::Done {
                let count = grouped(grown.load(Ordering::Relaxed));
                lines.push(Message::new("common.trees-grown").arg(count));
            }
            lines
        }));
        Ok(Outcome::Edit(edit))
    }

    fn check(&self, planner: &dyn TreePlanner, at: BlockPos) -> Result<(), Message> {
        if !self.is_foreign {
            return Ok(());
        }
        let nothing = vec![0; TREE_AREA * TREE_AREA * 16];
        // The tree stands in the chunk in the middle.
        let min = at.section().bounds().min().offset([-16, 0, -16]);
        for kind in &self.features {
            let site = TreeSite {
                kind,
                at,
                seed: 0,
                min,
                states: &nothing,
            };
            planner.plan(&site).ok_or_else(|| unknown(kind))?;
        }
        Ok(())
    }
}

/// The states of all blocks with a tag of the game.
pub fn tagged(table: &StateTable, tag: &str) -> StateSet {
    named_states(table, &format!("#minecraft:{tag}")).unwrap_or_default()
}

/// What gives way where trees meet: leaves and whatever is not solid.
fn loose(table: &StateTable) -> StateSet {
    let mut loose = table.all_but(table.with_fact(Fact::Solid));
    loose.unite(&tagged(table, "leaves"));
    loose
}

impl OneTree {
    /// The tree with a name or id; `None` if no tree can be called like that.
    fn named(text: &str) -> Option<Tree> {
        let name = text.to_ascii_lowercase();
        let mut kinds = KINDS.iter();
        if let Some((_, features, ground)) = kinds.find(|(names, ..)| names.contains(&&*name)) {
            let features = features.iter().map(|id| format!("minecraft:{id}").into());
            return Some(Tree {
                features: features.collect(),
                is_foreign: false,
                ground: *ground,
            });
        }
        let is_id = |c: char| c.is_ascii_alphanumeric() || "_-./:".contains(c);
        if name.is_empty() || !name.chars().all(is_id) {
            return None;
        }
        let id = if name.contains(':') {
            name
        } else {
            format!("minecraft:{name}")
        };
        Some(Tree {
            features: vec![id.into()],
            is_foreign: true,
            ground: Ground::Any,
        })
    }
}

impl Kind<SoulEdit> for OneTree {
    type Value = Tree;

    fn parse(&self, text: &str, _: &dyn Caller<SoulEdit>) -> Result<Tree, Fault> {
        Self::named(text).ok_or_else(|| Fault::all(text, unknown(text)))
    }

    fn suggest(&self, _: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
        for name in KINDS.iter().filter_map(|(names, ..)| names.first()) {
            offers.add(name);
        }
    }

    fn explain(&self) -> Message {
        Message::new("common.kind.tree")
    }
}

/// Says that there is no such kind of tree.
fn unknown(name: &str) -> Message {
    Message::new("common.unknown-tree").arg(name)
}

/// As the default of an argument. Whether the server has a tree with an id shows when it is used.
impl Rule for OneTree {
    type Value = String;

    fn read(&self, value: &Value<'_>) -> Result<String, Message> {
        let text = value.as_str().unwrap_or_default();
        Self::named(text).ok_or_else(|| unknown(text))?;
        Ok(text.to_owned())
    }

    fn write(&self, text: &String) -> String {
        Text.write(text)
    }
}
