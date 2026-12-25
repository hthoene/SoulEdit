//! What it costs to place blocks, in items.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use crate::common::state::{Block, Fact, StateId, StateTable};

/// Properties that say how many items are in a block.
const COUNTS: [&str; 6] = [
    "layers",
    "candles",
    "pickles",
    "eggs",
    "flower_amount",
    "segment_amount",
];
/// Blocks that hold an item for each side they cover.
const SIDED: [&str; 3] = ["glow_lichen", "sculk_vein", "resin_clump"];
const SIDES: [&str; 6] = ["down", "up", "north", "south", "west", "east"];
/// Plants that give more once they have grown, besides those with the tag.
const GROWING: [&str; 3] = ["nether_wart", "cocoa", "sweet_berry_bush"];
const CROPS: &str = "minecraft:crops";
/// Values of a property with which a block holds more than the item that places it.
const FILLED: [(&str, &str); 4] = [
    ("honey_level", "0"),
    ("charges", "0"),
    ("eye", "false"),
    ("berries", "false"),
];

/// An item by its place in the list of [`Prices`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Item(u16);

/// What placing a block takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Price {
    /// Nothing.
    Free,
    /// So many of an item.
    Items(Item, u8),
    /// No item places it, or nobody may place it this way.
    Impossible,
}

/// The price of every block state.
#[derive(Debug)]
pub struct Prices {
    table: Arc<StateTable>,
    states: Vec<Price>,
    items: Vec<Arc<str>>,
    free: Vec<String>,
}

impl Prices {
    /// `items` are all items that place a block, each with a state of that block. Blocks named in
    /// `free`, alone or with `#` as a tag, cost nothing, those in `never` cannot be placed. Air is always free.
    pub fn new<'a>(
        table: &Arc<StateTable>,
        items: impl IntoIterator<Item = (&'a str, StateId)>,
        free: &[String],
        never: &[String],
    ) -> Self {
        let mut names = Vec::<Arc<str>>::new();
        let mut placed = HashMap::new();
        for (name, state) in items {
            let Some(block) = table.block_of(state) else {
                continue;
            };
            placed.entry(block.name()).or_insert_with(|| {
                let item = u16::try_from(names.len()).unwrap_or(u16::MAX);
                names.push(Arc::from(name));
                Item(item)
            });
        }
        let crops: HashSet<_> = table.tag(CROPS).unwrap_or(&[]).iter().collect();
        let tagged = |list: &[String]| -> HashSet<_> {
            let tags = list.iter().filter_map(|entry| entry.strip_prefix('#'));
            let blocks = tags.filter_map(|tag| table.tag(tag));
            blocks.flatten().copied().collect()
        };
        let (free, never) = ((free, tagged(free)), (never, tagged(never)));
        let has = |(list, tagged): &(&[String], HashSet<_>), name: &str, state: StateId| {
            let short = name.strip_prefix("minecraft:").unwrap_or(name);
            let is_tagged = || table.id_of(state).is_some_and(|id| tagged.contains(&id));
            list.iter().any(|entry| entry == name || entry == short) || is_tagged()
        };
        let mut unpriced = BTreeSet::new();
        let air = table.with_fact(Fact::Air);
        let mut states = Vec::new();
        for state in table.states() {
            let price = table.block_of(state).map_or(Price::Impossible, |block| {
                let name = block.name();
                if air.contains(state) {
                    return Price::Free;
                }
                if has(&never, name, state) {
                    return Price::Impossible;
                }
                if has(&free, name, state) {
                    unpriced.insert(name.to_owned());
                    return Price::Free;
                }
                let grows = table.id_of(state).is_some_and(|id| crops.contains(&id));
                let item = placed.get(name).or_else(|| {
                    // Torches, signs, banners, heads and corals have a block of their own at walls,
                    // hanging and climbing plants one for all parts but the end.
                    let on_wall = name.replacen("wall_", "", 1);
                    let stem = name.strip_suffix("_plant").unwrap_or(name);
                    placed.get(&*on_wall).or_else(|| placed.get(stem))
                });
                item.map_or(Price::Impossible, |&item| of(block, state, item, grows))
            });
            states.push(price);
        }
        Self {
            table: Arc::clone(table),
            states,
            items: names,
            free: unpriced.into_iter().collect(),
        }
    }

    /// What a state costs. "Keep" costs nothing.
    pub fn of(&self, state: StateId) -> Price {
        if state == StateId::KEEP {
            return Price::Free;
        }
        let known = self.states.get(usize::from(state.get()));
        known.copied().unwrap_or(Price::Impossible)
    }

    /// The name of an item.
    pub fn name(&self, item: Item) -> &Arc<str> {
        &self.items[usize::from(item.0)]
    }

    /// The name of the block of a state.
    pub fn block(&self, state: StateId) -> Arc<str> {
        Arc::from(self.table.block_of(state).map_or("", Block::name))
    }

    /// Whether two states are of the same block and cost the same.
    pub(crate) fn is_same(&self, one: StateId, two: StateId) -> bool {
        one == two || self.table.id_of(one) == self.table.id_of(two) && self.of(one) == self.of(two)
    }

    /// Whether a block that turns from one into the other keeps what is in it.
    pub(crate) fn keeps_data(&self, from: StateId, to: StateId) -> bool {
        self.table.keeps_data(from, to)
    }

    /// Whether the same item places both.
    pub(crate) fn share_item(&self, one: StateId, two: StateId) -> bool {
        match [one, two].map(|state| self.of(state)) {
            [Price::Items(one, _), Price::Items(two, _)] => one == two,
            _ => false,
        }
    }

    /// The items that somebody can pay with.
    pub fn items(&self) -> impl Iterator<Item = (Item, &Arc<str>)> {
        (0..).map(Item).zip(&self.items)
    }

    /// The names of the blocks that cost nothing, sorted.
    pub fn free(&self) -> &[String] {
        &self.free
    }

    /// What replacing `old` by `new` takes and what it sets free. If both are of the same item,
    /// only the difference counts.
    pub(crate) fn exchange(&self, old: StateId, new: StateId) -> [Option<(Item, u8)>; 2] {
        let items = |price| match price {
            Price::Items(item, count) => Some((item, count)),
            Price::Free | Price::Impossible => None,
        };
        match [self.of(new), self.of(old)].map(items) {
            [Some((item, takes)), Some((other, gives))] if item == other => {
                let part = |count: u8| (count > 0).then_some((item, count));
                [
                    part(takes.saturating_sub(gives)),
                    part(gives.saturating_sub(takes)),
                ]
            }
            both => both,
        }
    }
}

/// The price of a state of a block that `item` places.
fn of(block: &Block, state: StateId, item: Item, grows: bool) -> Price {
    let value = |name: &str| block.property(name).and_then(|p| block.value(state, p));
    let short = block.name().rsplit(':').next().unwrap_or_default();
    let is_filled = |(name, empty): &(&str, &str)| value(name).is_some_and(|now| now != *empty);
    if FILLED.iter().any(is_filled)
        || (grows || GROWING.contains(&short)) && value("age").is_some_and(|age| age != "0")
        || short == "composter" && value("level").is_some_and(|level| level != "0")
    {
        return Price::Impossible;
    }
    // Only this half drops the item when it is broken.
    if value("half") == Some("upper") || value("part") == Some("foot") {
        return Price::Free;
    }
    if SIDED.contains(&short) {
        let covered = SIDES.iter().filter(|side| value(side) == Some("true"));
        let count = u8::try_from(covered.count()).unwrap_or(1);
        return Price::Items(item, count.max(1));
    }
    if value("type") == Some("double") {
        return Price::Items(item, 2);
    }
    let count = COUNTS.iter().find_map(|name| value(name)?.parse().ok());
    Price::Items(item, count.unwrap_or(1).max(1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::state::{DataVersion, StateInfo, StateTableBuilder};

    fn table() -> Arc<StateTable> {
        let mut builder = StateTableBuilder::new(DataVersion(1));
        let blocks: &[(&str, &[&str])] = &[
            ("air", &[""]),
            ("water", &[""]),
            ("torch", &[""]),
            ("wall_torch", &[""]),
            ("cobblestone_wall", &[""]),
            ("kelp_plant", &[""]),
            ("kelp", &[""]),
            ("slab", &["[type=bottom]", "[type=double]"]),
            ("snow", &["[layers=1]", "[layers=2]", "[layers=3]"]),
            ("door", &["[half=lower]", "[half=upper]"]),
            ("bed", &["[part=foot]", "[part=head]"]),
            ("wheat", &["[age=0]", "[age=1]"]),
            ("cactus", &["[age=0]", "[age=1]"]),
            ("beehive", &["[honey_level=0]", "[honey_level=5]"]),
            ("glow_lichen", &["[up=false]", "[up=true]"]),
            ("potted_fern", &[""]),
        ];
        let mut next = 0;
        for (name, states) in blocks {
            let name = format!("minecraft:{name}");
            let first = StateId::new(next).unwrap();
            next += u32::try_from(states.len()).unwrap();
            let infos = states.iter().map(|values| StateInfo {
                text: format!("{name}{values}"),
                facts: Vec::from_iter((name == "minecraft:air").then_some(Fact::Air)),
                map_color: 0,
                light: 0,
            });
            builder.add_block(&name, first, first, infos).unwrap();
        }
        builder.add_tag(CROPS, ["minecraft:wheat"]).unwrap();
        Arc::new(builder.finish().unwrap())
    }

    #[test]
    fn a_block_costs_what_it_drops_and_never_less() {
        let table = table();
        let names = [
            "torch",
            "cobblestone_wall",
            "kelp",
            "slab",
            "snow",
            "door",
            "bed",
            "wheat",
            "cactus",
            "beehive",
            "glow_lichen",
        ];
        let state = |text: &str| table.parse(text).unwrap();
        let items = names.map(|name| (name, state(name)));
        let prices = Prices::new(&table, items, &["water".to_owned()], &[]);
        let price = |text: &str| match prices.of(state(text)) {
            Price::Free => Some(("", 0)),
            Price::Items(item, count) => Some((&**prices.name(item), count)),
            Price::Impossible => None,
        };
        for (text, expected) in [
            ("air", Some(("", 0))),
            ("water", Some(("", 0))),
            ("torch", Some(("torch", 1))),
            ("wall_torch", Some(("torch", 1))),
            ("cobblestone_wall", Some(("cobblestone_wall", 1))),
            ("kelp_plant", Some(("kelp", 1))),
            ("slab[type=bottom]", Some(("slab", 1))),
            ("slab[type=double]", Some(("slab", 2))),
            ("snow[layers=3]", Some(("snow", 3))),
            ("door[half=lower]", Some(("door", 1))),
            ("door[half=upper]", Some(("", 0))),
            ("bed[part=foot]", Some(("", 0))),
            ("bed[part=head]", Some(("bed", 1))),
            ("wheat[age=0]", Some(("wheat", 1))),
            ("wheat[age=1]", None),
            ("cactus[age=1]", Some(("cactus", 1))),
            ("beehive[honey_level=5]", None),
            ("glow_lichen[up=true]", Some(("glow_lichen", 1))),
            ("potted_fern", None),
        ] {
            assert_eq!(price(text), expected, "{text}");
        }
        let exchange = |old: &str, new: &str| {
            let counts = prices.exchange(state(old), state(new));
            counts.map(|part| part.map_or(0, |(_, count)| count))
        };
        assert_eq!(exchange("snow[layers=1]", "snow[layers=3]"), [2, 0]);
        assert_eq!(exchange("snow[layers=3]", "snow[layers=1]"), [0, 2]);
        assert_eq!(exchange("snow[layers=3]", "torch"), [1, 3]);
        assert_eq!(prices.free(), ["minecraft:water"]);
        let tag = [format!("#{CROPS}")];
        let never = Prices::new(&table, items, &tag, &["minecraft:torch".to_owned()]);
        assert_eq!(never.of(state("wheat[age=1]")), Price::Free);
        assert_eq!(never.free(), ["minecraft:wheat"]);
        assert_eq!(never.of(state("torch")), Price::Impossible);
    }
}
