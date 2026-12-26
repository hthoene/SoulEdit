//! An older version of the game that differs in little.

use crate::common::nbt::{Compound, Limits, Tag, read_named, write_named};
use crate::common::state::{DataVersion, OldNumbers, StateId, StateTable};
use crate::upgrade::{RecordKind, Refused, Upgrade};

const LIMITS: Limits = Limits::of_bytes(1 << 24);

/// Upgrades by renaming: `grass_path` was the name of dirt, `hot_desert` that of the desert. Data
/// gets a `From` with its old version, and `Chest` becomes `minecraft:chest`, but for names with a
/// dot, which nobody knows; data with `Broken` or from before [`oldest`](Self::oldest) is refused.
/// Blocks with numbers become
/// what [`OldNumbers`] says, and the biome of the first column that of all; a chunk with more than [`most_entities`](Self::most_entities) block
/// entities takes too much memory.
#[derive(Debug)]
pub struct Renaming {
    states: StateTable,
    /// How many threads help.
    pub helpers: usize,
    /// The most block entities of a chunk.
    pub most_entities: usize,
    /// Whether it may not upgrade chunks.
    pub is_denied: bool,
    /// The oldest version of data that is upgraded.
    pub oldest: DataVersion,
}

impl Renaming {
    /// To the states of [`states`](super::states).
    pub fn new(helpers: usize) -> Self {
        Self {
            states: super::states(),
            helpers,
            most_entities: usize::MAX,
            is_denied: false,
            oldest: DataVersion(165),
        }
    }
}

impl Renaming {
    /// A section with a number of 16 bits for each block.
    fn section(&self, numbers: &OldNumbers, y: &Tag, kinds: &[i8], data: &[i8]) -> Option<Tag> {
        let mut palette = Vec::new();
        let mut places = Vec::new();
        for (at, kind) in kinds.iter().enumerate() {
            let half = data.get(at / 2)?.cast_unsigned() >> (at % 2 * 4) & 15;
            let state = numbers.state(kind.cast_unsigned(), half)?;
            let known = palette.iter().position(|&known| known == state);
            places.push(known.unwrap_or_else(|| {
                palette.push(state);
                palette.len() - 1
            }));
        }
        let bits = palette.len().next_power_of_two().trailing_zeros().max(4) as usize;
        let words = places.chunks(64 / bits).map(|places| {
            let places = places.iter().enumerate();
            places.fold(0, |word, (at, &place)| word | (place as u64) << (at * bits))
        });
        let words = words.map(u64::cast_signed).collect();
        let states = palette.iter().map(|&state| {
            let block = self.states.block_of(state)?;
            let properties = block.properties().iter().filter_map(|property| {
                let value = block.value(state, property)?;
                Some((property.name().into(), Tag::String(value.to_owned())))
            });
            Some(Tag::Compound(compound([
                ("Name", Tag::String(block.name().to_owned())),
                ("Properties", Tag::Compound(properties.collect())),
            ])))
        });
        let mut container = vec![("palette", Tag::List(states.collect::<Option<_>>()?))];
        if palette.len() > 1 {
            container.push(("data", Tag::LongArray(words)));
        }
        let blocks = Tag::Compound(compound(container));
        Some(Tag::Compound(compound([
            ("Y", y.clone()),
            ("block_states", blocks),
        ])))
    }
}

fn compound<'a>(entries: impl IntoIterator<Item = (&'a str, Tag)>) -> Compound {
    let entries = entries.into_iter();
    entries.map(|(name, value)| (name.into(), value)).collect()
}

impl Upgrade for Renaming {
    fn state(&self, _: DataVersion, text: &str) -> Option<StateId> {
        let text = text.strip_prefix("minecraft:").unwrap_or(text);
        let text = if text == "grass_path" { "dirt" } else { text };
        self.states.parse(text).ok()
    }

    fn biome(&self, _: DataVersion, name: &str) -> Option<String> {
        Some(name.replace("hot_desert", "desert"))
    }

    fn record(&self, _: RecordKind, from: DataVersion, nbt: &[u8]) -> Option<Vec<u8>> {
        let (_, mut data) = read_named(nbt, LIMITS).ok()?;
        if from < self.oldest || data.get("Broken").is_some() {
            return None;
        }
        let Some(Tag::String(id)) = data.get("id") else {
            return None;
        };
        if id.starts_with(|c: char| c.is_ascii_uppercase()) && !id.contains('.') {
            let id = format!("minecraft:{}", id.to_ascii_lowercase());
            data.insert("id", Tag::String(id));
        }
        data.insert("From", Tag::Int(from.0));
        let mut out = Vec::new();
        write_named("", &data, &mut out).ok()?;
        Some(out)
    }

    fn chunk(&self, from: DataVersion, _: &str, nbt: &[u8]) -> Result<Vec<u8>, Refused> {
        if self.is_denied {
            return Err(Refused::Denied);
        }
        let damaged = || Refused::Other("damaged".to_owned());
        let (_, chunk) = read_named(nbt, LIMITS).map_err(|_| damaged())?;
        let (Some(Tag::Int(version)), Some(Tag::Compound(level))) =
            (chunk.get("DataVersion"), chunk.get("Level"))
        else {
            return Err(damaged());
        };
        let (Some(Tag::List(sections)), Some(Tag::List(entities))) =
            (level.get("Sections"), level.get("TileEntities"))
        else {
            return Err(damaged());
        };
        if *version != from.0 {
            return Err(damaged());
        }
        if entities.len() > self.most_entities {
            return Err(Refused::TooLarge);
        }
        let numbers = OldNumbers::new(&self.states);
        let biome = match level.get("Biomes") {
            Some(Tag::ByteArray(all)) if all.first() == Some(&2) => Some("minecraft:desert"),
            Some(_) => Some("minecraft:plains"),
            None => None,
        };
        let upgraded = sections.iter().map(|section| {
            let Tag::Compound(section) = section else {
                return None;
            };
            let (Some(y), Some(Tag::ByteArray(kinds)), Some(Tag::ByteArray(data))) =
                (section.get("Y"), section.get("Blocks"), section.get("Data"))
            else {
                return None;
            };
            let mut section = self.section(&numbers, y, kinds, data)?;
            if let (Some(name), Tag::Compound(section)) = (biome, &mut section) {
                let palette = Tag::List(vec![Tag::String(name.to_owned())]);
                section.insert(
                    "noise_biomes",
                    Tag::Compound(compound([("palette", palette)])),
                );
            }
            Some(section)
        });
        let upgraded = upgraded.collect::<Option<Vec<_>>>().ok_or_else(damaged)?;
        let now = Tag::Int(self.states.data_version().0);
        let chunk = [("DataVersion", now), ("sections", Tag::List(upgraded))];
        let mut out = Vec::new();
        write_named("", &compound(chunk), &mut out).map_err(|_| damaged())?;
        Ok(out)
    }

    fn helpers(&self) -> usize {
        self.helpers
    }

    fn help(&self, mut job: Box<dyn FnMut() -> bool + Send>) {
        std::thread::spawn(move || while job() {});
    }

    fn rest(&self) {
        std::thread::yield_now();
    }
}
