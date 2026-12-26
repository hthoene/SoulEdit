//! All block states of the server with their names, properties, facts and tags.

use std::collections::HashMap;
use std::fmt;
use std::ops::{Range, RangeInclusive};

use super::{StateId, StateSet};

/// Tags of blocks that keep their data when one turns into another of the same tag.
const WEATHERING: [&str; 2] = ["copper_chests", "copper_golem_statues"];

/// The game's number for the form of its saved data. Block names, properties and NBT that leave
/// the process are always stored together with it, so that they can be upgraded later.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DataVersion(pub i32);

/// A kind of block by its place in [`StateTable::blocks`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BlockId(pub(super) u16);

/// What is known about a block state besides its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fact {
    /// One of the kinds of air.
    Air,
    /// Stops movement.
    Solid,
    /// The collision shape fills the whole cube.
    FullCube,
    /// Water or lava, source or flowing.
    Liquid,
    /// Has a block entity.
    BlockEntity,
}

const FACTS: usize = Fact::BlockEntity as usize + 1;

/// All block states with their names, properties, facts and tags. Immutable; a change of tags
/// needs a new one.
#[derive(Clone, Debug)]
pub struct StateTable {
    version: DataVersion,
    blocks: Vec<Block>,
    names: HashMap<Box<str>, BlockId>,
    /// The block of each state.
    owners: Vec<BlockId>,
    facts: [StateSet; FACTS],
    /// The colour of each state on maps, by its place in `palette` counted from 1; 0 for none.
    map_colors: Vec<u8>,
    /// Those colours as `0xrrggbb`, each once.
    palette: Vec<u32>,
    light: Vec<u8>,
    /// How much light each state takes.
    opacity: Vec<u8>,
    tags: HashMap<Box<str>, Box<[BlockId]>>,
}

impl BlockId {
    /// Its place in [`StateTable::blocks`].
    pub const fn get(self) -> usize {
        self.0 as usize
    }
}

/// A kind of block.
#[derive(Clone, Debug)]
pub struct Block {
    name: Box<str>,
    first: u16,
    count: u16,
    default: StateId,
    properties: Vec<Property>,
}

/// A property of a block, such as `facing`, with its possible values.
#[derive(Clone, Debug)]
pub struct Property {
    name: Box<str>,
    values: Vec<Box<str>>,
    /// The distance between two states that differ by one value.
    stride: u16,
}

/// Why a text names no block state.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(missing_docs, reason = "the fields are the names in question")]
pub enum StateError {
    /// Not of the form `name[property=value,...]`.
    Syntax,
    /// The server has no such block.
    UnknownBlock(String),
    /// The block has no such property.
    UnknownProperty { block: BlockId, property: String },
    /// The property has no such value.
    UnknownValue {
        block: BlockId,
        property: String,
        value: String,
    },
}

/// Why the server's data makes no table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TableError {
    /// The states of this block are not all combinations of its properties in a regular order.
    Layout(String),
    /// No block claims this number, or two do.
    Numbering(u32),
    /// A tag names a block that does not exist.
    UnknownBlock(String),
}

/// What the server tells about one state.
#[derive(Clone, Debug, Default)]
pub struct StateInfo {
    /// The full text, such as `minecraft:oak_log[axis=x]`.
    pub text: String,
    /// The facts that hold.
    pub facts: Vec<Fact>,
    /// Its colour on maps as `0xrrggbb`; none for what maps look through.
    pub map_color: Option<u32>,
    /// How much light it gives, 0 to 15.
    pub light: u8,
    /// How much light it takes, 0 to 15.
    pub opacity: u8,
}

/// Collects what the server tells for a [`StateTable`].
#[derive(Debug)]
pub struct StateTableBuilder {
    table: StateTable,
}

impl StateTableBuilder {
    /// Starts a table for a server whose saved data has `version`.
    pub fn new(version: DataVersion) -> Self {
        Self {
            table: StateTable {
                version,
                blocks: Vec::new(),
                names: HashMap::new(),
                owners: Vec::new(),
                facts: [const { StateSet::new() }; FACTS],
                map_colors: Vec::new(),
                palette: Vec::new(),
                light: Vec::new(),
                opacity: Vec::new(),
                tags: HashMap::new(),
            },
        }
    }

    /// Adds the next block. Blocks come in the order of their states' numbers, beginning with 0;
    /// `states` are all of its states in the same order.
    pub fn add_block(
        &mut self,
        name: &str,
        first: StateId,
        default: StateId,
        states: impl IntoIterator<Item = StateInfo>,
    ) -> Result<(), TableError> {
        let table = &mut self.table;
        let layout = || TableError::Layout(name.to_owned());
        if usize::from(first.get()) != table.owners.len() {
            return Err(TableError::Numbering(first.get().into()));
        }
        let id = BlockId(u16::try_from(table.blocks.len()).map_err(|_| layout())?);
        let mut texts = Vec::new();
        for (state, info) in (u32::from(first.get())..).zip(states) {
            let state = StateId::new(state).ok_or(TableError::Numbering(state))?;
            for fact in info.facts {
                table.facts[fact as usize].insert(state);
            }
            let color = info
                .map_color
                .map_or(0, |rgb| place(&mut table.palette, rgb));
            table.map_colors.push(color);
            table.light.push(info.light);
            table.opacity.push(info.opacity);
            table.owners.push(id);
            texts.push(info.text);
        }
        let count = u16::try_from(texts.len()).map_err(|_| layout())?;
        let properties = properties(name, &texts).ok_or_else(layout)?;
        let block = Block {
            name: name.into(),
            first: first.get(),
            count,
            default,
            properties,
        };
        if !block.states().contains(&default.get()) || table.names.contains_key(name) {
            return Err(layout());
        }
        table.blocks.push(block);
        table.names.insert(name.into(), id);
        Ok(())
    }

    /// Adds a tag, such as `minecraft:wool`, with the names of its blocks.
    pub fn add_tag<'a>(
        &mut self,
        name: &str,
        blocks: impl IntoIterator<Item = &'a str>,
    ) -> Result<(), TableError> {
        let find = |block| {
            let known = self.table.find(block);
            known.ok_or_else(|| TableError::UnknownBlock(block.to_owned()))
        };
        let blocks = blocks.into_iter().map(find).collect::<Result<_, _>>()?;
        self.table.tags.insert(name.into(), blocks);
        Ok(())
    }

    /// The finished table.
    pub fn finish(self) -> Result<StateTable, TableError> {
        if self.table.blocks.is_empty() {
            return Err(TableError::Numbering(0));
        }
        Ok(self.table)
    }
}

impl StateTable {
    /// Starts a table with the same blocks and numbers but no tags, for the tags of reloaded data
    /// packs.
    pub fn without_tags(&self) -> StateTableBuilder {
        let mut table = self.clone();
        table.tags.clear();
        StateTableBuilder { table }
    }

    /// The version of the game's data these names belong to. Whatever stores a name or NBT stores
    /// this next to it.
    pub const fn data_version(&self) -> DataVersion {
        self.version
    }

    /// All kinds of blocks.
    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    /// The block of an id of this table.
    pub fn block(&self, id: BlockId) -> &Block {
        &self.blocks[usize::from(id.0)]
    }

    /// The kind of block a state belongs to, `None` for [`StateId::KEEP`] and unknown numbers.
    pub fn block_of(&self, state: StateId) -> Option<&Block> {
        self.id_of(state).map(|id| self.block(id))
    }

    /// The id of that kind of block.
    pub fn id_of(&self, state: StateId) -> Option<BlockId> {
        self.owners.get(usize::from(state.get())).copied()
    }

    /// Whether a block keeps its data, such as the contents of a chest, if its state turns from one
    /// into the other: the same block does, and copper chests and golems that weather or are waxed.
    pub fn keeps_data(&self, from: StateId, to: StateId) -> bool {
        let (Some(from), Some(to)) = (self.id_of(from), self.id_of(to)) else {
            return false;
        };
        let are_both = |name: &str| {
            let blocks = self.tag(name).unwrap_or(&[]);
            blocks.contains(&from) && blocks.contains(&to)
        };
        from == to || WEATHERING.iter().any(|name| are_both(name))
    }

    /// The block of a name; without a namespace it is one of `minecraft:`.
    pub fn find(&self, name: &str) -> Option<BlockId> {
        find(&self.names, name).copied()
    }

    /// The blocks of a tag; without a namespace it is one of `minecraft:`.
    pub fn tag(&self, name: &str) -> Option<&[BlockId]> {
        find(&self.tags, name).map(AsRef::as_ref)
    }

    /// The names of all tags, in no particular order.
    pub fn tags(&self) -> impl Iterator<Item = &str> {
        self.tags.keys().map(AsRef::as_ref)
    }

    /// All states.
    pub fn states(&self) -> impl Iterator<Item = StateId> + use<> {
        (0..u32::try_from(self.owners.len()).unwrap_or(0)).filter_map(StateId::new)
    }

    /// The state with a number of [`Block::states`], `None` for unknown numbers.
    pub fn state(&self, number: u16) -> Option<StateId> {
        (usize::from(number) < self.owners.len()).then(|| StateId::new(number.into()))?
    }

    /// The states that are not in `states`.
    pub fn all_but(&self, states: &StateSet) -> StateSet {
        let mut others = StateSet::first(self.owners.len());
        others.subtract(states);
        others
    }

    /// The states a fact holds for.
    pub const fn with_fact(&self, fact: Fact) -> &StateSet {
        &self.facts[fact as usize]
    }

    /// The colour of a state on maps as `0xrrggbb`; `None` for one without and unknown numbers.
    pub fn map_color(&self, state: StateId) -> Option<u32> {
        let place = *self.map_colors.get(usize::from(state.get()))?;
        let at = usize::from(place).checked_sub(1)?;
        self.palette.get(at).copied()
    }

    /// The states that give so much light themselves.
    pub fn giving_light(&self, levels: &RangeInclusive<u8>) -> StateSet {
        self.within(&self.light, levels)
    }

    /// The states that take so much of the light that falls on them.
    pub fn taking_light(&self, levels: &RangeInclusive<u8>) -> StateSet {
        self.within(&self.opacity, levels)
    }

    /// The states whose value lies in a range.
    fn within(&self, values: &[u8], range: &RangeInclusive<u8>) -> StateSet {
        let states = self.states().zip(values);
        let inside = states.filter(|(_, value)| range.contains(value));
        inside.map(|(state, _)| state).collect()
    }

    /// The state of a text such as `oak_log[axis=x]`. Properties that are not named have the
    /// block's default.
    pub fn parse(&self, text: &str) -> Result<StateId, StateError> {
        let (name, list) = split(text).ok_or(StateError::Syntax)?;
        let id = self
            .find(name)
            .ok_or_else(|| StateError::UnknownBlock(name.to_owned()))?;
        let block = self.block(id);
        pairs(list).try_fold(block.default, |state, pair| {
            let (key, value) = pair.ok_or(StateError::Syntax)?;
            let property = block
                .property(key)
                .ok_or_else(|| StateError::UnknownProperty {
                    block: id,
                    property: key.to_owned(),
                })?;
            block
                .with(state, property, value)
                .ok_or_else(|| StateError::UnknownValue {
                    block: id,
                    property: key.to_owned(),
                    value: value.to_owned(),
                })
        })
    }

    /// The full text of a state, the form for files. [`StateId::KEEP`] and unknown numbers have
    /// none and give an empty text.
    pub fn text(&self, state: StateId) -> impl fmt::Display + '_ {
        fmt::from_fn(move |f| {
            let Some(block) = self.block_of(state) else {
                return Ok(());
            };
            f.write_str(&block.name)?;
            for (at, property) in block.properties.iter().enumerate() {
                let value = block.value(state, property).unwrap_or_default();
                let open = if at == 0 { '[' } else { ',' };
                write!(f, "{open}{}={value}", property.name)?;
            }
            f.write_str(if block.properties.is_empty() { "" } else { "]" })
        })
    }
}

impl Block {
    /// The name with namespace.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The state a block gets if nothing else is said.
    pub const fn default_state(&self) -> StateId {
        self.default
    }

    /// The numbers of its states.
    pub const fn states(&self) -> Range<u16> {
        // The table refuses numbers above 65534.
        self.first..self.first.saturating_add(self.count)
    }

    /// Its properties.
    pub fn properties(&self) -> &[Property] {
        &self.properties
    }

    /// The property of a name.
    pub fn property(&self, name: &str) -> Option<&Property> {
        self.properties.iter().find(|p| *p.name == *name)
    }

    /// The value `property` of this block has in `state`; `None` if the state is not one of this
    /// block.
    pub fn value<'a>(&self, state: StateId, property: &'a Property) -> Option<&'a str> {
        property
            .values
            .get(self.digit(state, property)?)
            .map(AsRef::as_ref)
    }

    /// `state` with another value of `property`; `None` if the state is not one of this block or
    /// the property has no such value.
    pub fn with(&self, state: StateId, property: &Property, value: &str) -> Option<StateId> {
        let old = self.digit(state, property)?;
        let new = property.values.iter().position(|v| **v == *value)?;
        let base = usize::from(state.get()) - old * usize::from(property.stride);
        StateId::new(u32::try_from(base + new * usize::from(property.stride)).ok()?)
    }

    fn digit(&self, state: StateId, property: &Property) -> Option<usize> {
        let at = self
            .states()
            .contains(&state.get())
            .then(|| state.get() - self.first)?;
        Some(property.digit(usize::from(at)))
    }
}

impl Property {
    /// The name, such as `facing`.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The possible values.
    pub fn values(&self) -> impl Iterator<Item = &str> {
        self.values.iter().map(AsRef::as_ref)
    }

    fn digit(&self, state_in_block: usize) -> usize {
        state_in_block / usize::from(self.stride) % self.values.len()
    }
}

/// The place of a colour in the palette, counted from 1. There are 61 on maps; 0, which is none,
/// for more than 255.
fn place(palette: &mut Vec<u32>, rgb: u32) -> u8 {
    let known = palette.iter().position(|known| *known == rgb);
    let at = known.unwrap_or_else(|| {
        palette.push(rgb);
        palette.len() - 1
    });
    u8::try_from(at + 1).unwrap_or(0)
}

/// Finds the properties behind the texts of all states of a block and checks that number and text
/// fit together for each state.
fn properties(name: &str, texts: &[String]) -> Option<Vec<Property>> {
    let lists: Vec<Vec<(&str, &str)>> = texts
        .iter()
        .map(|text| {
            let (block, list) = split(text)?;
            (block == name).then(|| pairs(list).collect::<Option<_>>())?
        })
        .collect::<Option<_>>()?;
    let first = lists.first()?;
    let mut found = Vec::with_capacity(first.len());
    for (at, &(key, start)) in first.iter().enumerate() {
        let mut values: Vec<Box<str>> = Vec::new();
        for list in &lists {
            let value = list.get(at).filter(|(k, _)| *k == key)?.1;
            if !values.iter().any(|v| **v == *value) {
                values.push(value.into());
            }
        }
        let stride = lists
            .iter()
            .position(|list| list[at].1 != start)
            .unwrap_or(1);
        found.push(Property {
            name: key.into(),
            values,
            stride: u16::try_from(stride).ok()?,
        });
    }
    let combinations = found
        .iter()
        .try_fold(1_usize, |n, p| n.checked_mul(p.values.len()))?;
    let regular = lists.iter().enumerate().all(|(state, list)| {
        list.len() == found.len()
            && found
                .iter()
                .zip(list)
                .all(|(p, (_, value))| *p.values[p.digit(state)] == **value)
    });
    (combinations == lists.len() && regular).then_some(found)
}

/// Splits `name[list]` or `name`.
fn split(text: &str) -> Option<(&str, &str)> {
    let Some((name, rest)) = text.split_once('[') else {
        return (!text.is_empty()).then_some((text, ""));
    };
    let list = rest.strip_suffix(']')?;
    (!name.is_empty()).then_some((name, list))
}

/// The pairs of `key=value,key=value`, `None` for each part that is no pair.
fn pairs(list: &str) -> impl Iterator<Item = Option<(&str, &str)>> {
    let parts = list.split(',').filter(move |_| !list.is_empty());
    parts.map(|part| {
        let (key, value) = part.split_once('=')?;
        Some((key.trim(), value.trim()))
    })
}

fn find<'a, T>(known: &'a HashMap<Box<str>, T>, name: &str) -> Option<&'a T> {
    if name.contains(':') {
        known.get(name)
    } else {
        known.get(["minecraft:", name].concat().as_str())
    }
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax => f.write_str("not of the form name[property=value]"),
            Self::UnknownBlock(name) => write!(f, "unknown block {name}"),
            Self::UnknownProperty { property, .. } => write!(f, "unknown property {property}"),
            Self::UnknownValue {
                property, value, ..
            } => write!(f, "unknown value {value} of property {property}"),
        }
    }
}

impl std::error::Error for StateError {}

impl fmt::Display for TableError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Layout(name) => write!(f, "the states of {name} have no regular order"),
            Self::Numbering(id) => write!(f, "block state {id} is missing or claimed twice"),
            Self::UnknownBlock(name) => write!(f, "a tag names the unknown block {name}"),
        }
    }
}

impl std::error::Error for TableError {}

#[cfg(test)]
mod tests {
    use super::*;

    fn states(texts: &[&str]) -> Vec<StateInfo> {
        let info = |text: &&str| StateInfo {
            text: (*text).to_owned(),
            ..StateInfo::default()
        };
        texts.iter().map(info).collect()
    }

    fn id(n: u32) -> StateId {
        StateId::new(n).unwrap()
    }

    fn table() -> StateTable {
        let mut builder = StateTableBuilder::new(DataVersion(5023));
        let mut air = states(&["minecraft:air"]);
        air[0].facts.push(Fact::Air);
        builder
            .add_block("minecraft:air", id(0), id(0), air)
            .unwrap();
        let log = [
            "minecraft:log[axis=x,wet=true]",
            "minecraft:log[axis=x,wet=false]",
            "minecraft:log[axis=y,wet=true]",
            "minecraft:log[axis=y,wet=false]",
        ];
        builder
            .add_block("minecraft:log", id(1), id(4), states(&log))
            .unwrap();
        builder
            .add_block("mod:log", id(5), id(5), states(&["mod:log"]))
            .unwrap();
        builder
            .add_tag("minecraft:logs", ["log", "mod:log"])
            .unwrap();
        builder.finish().unwrap()
    }

    #[test]
    fn every_state_is_found_again_by_its_text() {
        let table = table();
        for state in table.states() {
            assert_eq!(table.parse(&table.text(state).to_string()), Ok(state));
        }
        assert_eq!(
            table.text(id(2)).to_string(),
            "minecraft:log[axis=x,wet=false]"
        );
        assert_eq!(table.text(StateId::KEEP).to_string(), "");
    }

    #[test]
    fn unnamed_properties_have_the_default_value() {
        let table = table();
        assert_eq!(table.parse("log"), Ok(id(4)));
        assert_eq!(table.parse("log[wet=true]"), Ok(id(3)));
        assert_eq!(table.parse("log[]"), Ok(id(4)));
        assert_eq!(table.parse("mod:log"), Ok(id(5)));
    }

    #[test]
    fn a_wrong_text_names_what_is_unknown() {
        let table = table();
        let log = table.find("log").unwrap();
        for (text, error) in [
            ("", StateError::Syntax),
            ("log[axis=x", StateError::Syntax),
            ("log[axis]", StateError::Syntax),
            ("logg", StateError::UnknownBlock("logg".into())),
            (
                "log[half=top]",
                StateError::UnknownProperty {
                    block: log,
                    property: "half".into(),
                },
            ),
            (
                "log[axis=q]",
                StateError::UnknownValue {
                    block: log,
                    property: "axis".into(),
                    value: "q".into(),
                },
            ),
        ] {
            assert_eq!(table.parse(text), Err(error), "{text}");
        }
    }

    #[test]
    fn facts_and_tags_are_answered_as_given() {
        let table = table();
        assert_eq!(
            table.with_fact(Fact::Air).iter().collect::<Vec<_>>(),
            [id(0)]
        );
        assert!(table.with_fact(Fact::Solid).is_empty());
        let names = table
            .tag("logs")
            .unwrap()
            .iter()
            .map(|&b| table.block(b).name());
        assert_eq!(names.collect::<Vec<_>>(), ["minecraft:log", "mod:log"]);
        assert_eq!(table.tag("wool"), None);
    }

    #[test]
    fn colours_and_light_are_answered_as_given() {
        let mut infos = states(&["a:b[x=1]", "a:b[x=2]", "a:b[x=3]", "a:b[x=4]"]);
        let facts = [(Some(0), 0), (None, 1), (Some(0x99_3333), 15), (Some(0), 1)];
        for (info, (color, opacity)) in infos.iter_mut().zip(facts) {
            (info.map_color, info.opacity) = (color, opacity);
        }
        let mut builder = StateTableBuilder::new(DataVersion(1));
        builder.add_block("a:b", id(0), id(0), infos).unwrap();
        let told = builder.finish().unwrap();
        let colors = told.states().map(|state| told.map_color(state));
        assert!(colors.eq([Some(0), None, Some(0x99_3333), Some(0)]));
        assert_eq!(told.map_color(StateId::KEEP), None);
        let taking = |levels| told.taking_light(&levels).iter().collect::<Vec<_>>();
        assert_eq!(taking(1..=14), [id(1), id(3)]);
        assert_eq!(taking(0..=15).len(), 4);
    }

    #[test]
    fn new_tags_replace_the_old_ones_and_leave_all_numbers() {
        let old = table();
        let mut builder = old.without_tags();
        builder.add_tag("mod:wood", ["mod:log"]).unwrap();
        let new = builder.finish().unwrap();
        assert_eq!(new.tag("logs"), None);
        assert_eq!(
            new.tag("mod:wood"),
            new.find("mod:log").as_ref().map(std::slice::from_ref)
        );
        assert!(old.tag("logs").is_some() && old.tag("mod:wood").is_none());
        for state in old.states() {
            assert_eq!(new.text(state).to_string(), old.text(state).to_string());
        }
    }

    #[test]
    fn data_that_does_not_fit_together_makes_no_table() {
        let add = |first, default, texts: &[&str]| {
            StateTableBuilder::new(DataVersion(1)).add_block(
                "a:b",
                id(first),
                id(default),
                states(texts),
            )
        };
        let layout = Err(TableError::Layout("a:b".into()));
        assert_eq!(add(1, 1, &["a:b"]), Err(TableError::Numbering(1)));
        assert_eq!(add(0, 1, &["a:b"]), layout);
        assert_eq!(add(0, 0, &["a:c"]), layout);
        assert_eq!(add(0, 0, &["a:b[x=1,y=1]", "a:b[x=2,y=2]"]), layout);
        assert_eq!(add(0, 0, &["a:b[x=1]", "a:b[x=2]", "a:b[x=1]"]), layout);
        assert_eq!(add(0, 0, &["a:b[x=1]", "a:b[y=1]"]), layout);
    }
}
