//! The kinds of trees players can name.

use souledit_core::common::state::{Fact, StateSet, StateTable};

use crate::common::caller::Caller;
use crate::common::fault::Fault;
use crate::common::kind::Kind;
use crate::common::message::Message;
use crate::common::suggest::Offers;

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
    pub fn ground(&self, table: &StateTable) -> StateSet {
        let mut ground = StateSet::new();
        for tag in self.ground.tags() {
            ground.unite(&tagged(table, tag));
        }
        ground
    }

    /// What must not be right above the ground.
    pub fn blocked(&self, table: &StateTable) -> StateSet {
        let mut blocked = table.with_fact(Fact::Solid).clone();
        if !matches!(self.ground, Ground::Swamp | Ground::Any) {
            blocked.unite(table.with_fact(Fact::Liquid));
        }
        blocked
    }
}

/// The states of all blocks with a tag of the game.
fn tagged(table: &StateTable, tag: &str) -> StateSet {
    let blocks = table.tag(&format!("minecraft:{tag}")).unwrap_or_default();
    let numbers = blocks.iter().flat_map(|&id| table.block(id).states());
    numbers.filter_map(|number| table.state(number)).collect()
}

/// What gives way where trees meet: leaves and whatever is not solid.
pub fn loose(table: &StateTable) -> StateSet {
    let mut loose = table.all_but(table.with_fact(Fact::Solid));
    loose.unite(&tagged(table, "leaves"));
    loose
}

impl Kind for OneTree {
    type Value = Tree;

    fn parse(&self, text: &str, _: &dyn Caller) -> Result<Tree, Fault> {
        let name = text.to_ascii_lowercase();
        let mut kinds = KINDS.iter();
        if let Some((_, features, ground)) = kinds.find(|(names, ..)| names.contains(&&*name)) {
            let features = features.iter().map(|id| format!("minecraft:{id}").into());
            return Ok(Tree {
                features: features.collect(),
                is_foreign: false,
                ground: *ground,
            });
        }
        let is_id = |c: char| c.is_ascii_alphanumeric() || "_-./:".contains(c);
        if name.is_empty() || !name.chars().all(is_id) {
            return Err(Fault::all(text, unknown(text)));
        }
        let id = if name.contains(':') {
            name
        } else {
            format!("minecraft:{name}")
        };
        Ok(Tree {
            features: vec![id.into()],
            is_foreign: true,
            ground: Ground::Any,
        })
    }

    fn suggest(&self, _: &dyn Caller, offers: &mut Offers<'_>) {
        for name in KINDS.iter().filter_map(|(names, ..)| names.first()) {
            offers.add(name);
        }
    }

    fn explain(&self) -> Message {
        Message::new("common.kind.tree")
    }
}

/// Says that there is no such kind of tree.
pub fn unknown(name: &str) -> Message {
    Message::new("common.unknown-tree").arg(name)
}
