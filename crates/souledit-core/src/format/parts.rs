//! What a format reads: sizes and versions from the outline, then blocks, names and block entities
//! in the order of the file.

use std::sync::Arc;

use super::filling::Filling;
use super::palette::{Age, Palette, Strange};
use super::{FormatError, Reads};
use crate::clipboard::{Clipboard, ContentBuilder, Grid};
use crate::common::biome::{BiomeId, BiomeTable};
use crate::common::nbt::{Compound, EncodedCompound, Tag};
use crate::common::pos::{BlockBox, BlockIndex, BlockPos};
use crate::common::section::{BlockEntity, Section};
use crate::common::state::{DataVersion, Fact, StateId, StateTable};
use crate::engine::{Memory, Permit};

/// Farther away no block lies, whatever a file says. Leaves room to calculate.
const FARTHEST: u32 = 1 << 30;

/// What the outline of a file says about the whole.
#[derive(Debug)]
pub struct Header {
    /// Blocks along x, y and z.
    pub size: [u32; 3],
    /// Where the lowest corner was in the world.
    pub corner: [i32; 3],
    /// Where the lowest corner lies seen from the place it is pasted at.
    pub offset: [i32; 3],
    /// The version of the game's data.
    pub version: DataVersion,
    /// How many entities there are.
    pub entities: u64,
    /// Reads the content.
    pub content: Box<dyn Reads>,
}

/// What this server knows and allows.
#[derive(Clone, Debug)]
pub struct Bounds {
    /// Its block states.
    pub states: Arc<StateTable>,
    /// Its biomes.
    pub biomes: Arc<BiomeTable>,
    /// The memory of all clipboards.
    pub memory: Arc<Memory>,
    /// Bytes that may be used beyond its bound, since a clipboard that is replaced frees them.
    pub spare: usize,
    /// The largest volume.
    pub max_volume: u64,
    /// The most block entities.
    pub max_block_entities: u64,
}

/// The content of a file as far as it was read.
#[derive(Debug)]
pub struct Parts {
    /// The numbers of the blocks.
    pub blocks: Filling,
    /// The numbers of the biomes, if there are any; one layer if it holds for all heights.
    pub biomes: Option<Filling>,
    bounds: Bounds,
    /// The box and what lies where it is pasted.
    place: (BlockBox, BlockPos),
    age: Age,
    block_names: Palette<StateId>,
    biome_names: Palette<BiomeId>,
    block_entities: Vec<(BlockPos, EncodedCompound)>,
    /// Those with data of an older version.
    outdated: u64,
    permit: Permit,
}

/// The way from [`Parts`] to a clipboard, section by section.
#[derive(Debug)]
pub struct Packing {
    parts: Parts,
    builder: ContentBuilder,
    /// The number of the next section.
    next: usize,
    count: usize,
    /// The first block entity of the next section.
    entity: usize,
    strange: Strange,
    air: StateId,
    numbers: Section<u16>,
    blocks: Section,
    biomes: Section<BiomeId>,
}

impl Header {
    /// The box and the block that lies where it is pasted.
    fn place(&self) -> Option<(BlockBox, BlockPos)> {
        let near = |n: &i32| n.unsigned_abs() <= FARTHEST;
        let fits = self.size.iter().all(|size| (1..=FARTHEST).contains(size))
            && self.corner.iter().chain(&self.offset).all(near);
        let [x, y, z] = self.corner;
        let corner = BlockPos::new(x, y, z);
        let far = self.size.map(|size| size.cast_signed() - 1);
        let bounds = || BlockBox::new(corner, corner.offset(far));
        let origin = || corner.offset(self.offset.map(|n| -n));
        fits.then(|| (bounds(), origin()))
    }
}

impl Parts {
    /// Nothing yet of a file. Fails if it is too large.
    pub fn new(header: &Header, bounds: Bounds) -> Result<Self, FormatError> {
        let place = header.place().ok_or(FormatError::Damaged)?;
        let (volume, most) = (place.0.volume(), bounds.max_volume);
        if volume > most {
            return Err(FormatError::TooLarge { volume, most });
        }
        Ok(Self {
            blocks: Filling::new(place.0, &bounds.memory, bounds.spare)?,
            biomes: None,
            place,
            age: Age {
                file: header.version,
                server: bounds.states.data_version(),
            },
            block_names: Palette::default(),
            biome_names: Palette::default(),
            block_entities: Vec::new(),
            outdated: 0,
            permit: bounds.memory.take(0),
            bounds,
        })
    }

    /// Whether the file is of a newer version than the server.
    pub fn is_newer(&self) -> bool {
        self.age.file > self.age.server
    }

    /// Names the number of a block state.
    pub fn name_block(&mut self, number: i64, text: &str) -> Result<(), FormatError> {
        let states = &self.bounds.states;
        self.block_names.name(number, text, self.age, states)
    }

    /// Names the number of a biome.
    pub fn name_biome(&mut self, number: i64, text: &str) -> Result<(), FormatError> {
        let biomes = &self.bounds.biomes;
        self.biome_names.name(number, text, self.age, biomes)
    }

    /// Where the numbers of the biomes go: one for each block, or `flat` one for each column.
    pub fn biomes(&mut self, flat: bool) -> Result<&mut Filling, FormatError> {
        if let Some(ref mut biomes) = self.biomes {
            return Ok(biomes);
        }
        let mut area = self.place.0;
        if flat {
            let max = area.max();
            let top = BlockPos::new(max.x, area.min().y, max.z);
            area = BlockBox::new(area.min(), top);
        }
        let biomes = Filling::new(area, &self.bounds.memory, self.bounds.spare)?;
        Ok(self.biomes.insert(biomes))
    }

    /// Sets a single block, counted from the lowest corner.
    pub fn block(&mut self, at: [i32; 3], number: i64) -> Result<(), FormatError> {
        let number = u16::try_from(number).map_err(|_| FormatError::Damaged)?;
        self.blocks.set(self.inside(at)?, number)
    }

    /// Takes the data of a block, counted from the lowest corner. The type can stand in it as `id`
    /// or be given.
    pub fn block_entity(
        &mut self,
        at: [i32; 3],
        id: Option<Tag>,
        mut data: Compound,
    ) -> Result<(), FormatError> {
        let at = self.inside(at)?;
        for place in ["x", "y", "z"] {
            data.remove(place);
        }
        let id = data.remove("id").or(id);
        if self.age.is_older() && data.iter().any(|(_, value)| !is_empty(value)) {
            self.outdated += 1;
        }
        if let Some(id) = id {
            data.insert("id", id);
        }
        let most = self.bounds.max_block_entities;
        if self.block_entities.len() as u64 >= most {
            return Err(FormatError::TooManyBlockEntities { most });
        }
        let data = EncodedCompound::new(&data)?;
        let bytes = data.as_bytes().len() + size_of::<(BlockPos, EncodedCompound)>();
        if !self.permit.grow(bytes, self.bounds.spare) {
            return Err(FormatError::MemoryFull);
        }
        self.block_entities.push((at, data));
        Ok(())
    }

    fn inside(&self, at: [i32; 3]) -> Result<BlockPos, FormatError> {
        let area = self.place.0;
        let is_inside = at
            .iter()
            .zip(area.size())
            .all(|(&at, size)| u32::try_from(at).is_ok_and(|at| at < size));
        let at = is_inside.then(|| area.min().offset(at));
        at.ok_or(FormatError::Damaged)
    }

    /// Everything is there.
    pub fn pack(mut self) -> Result<Packing, FormatError> {
        if self.block_names.is_empty() {
            return Err(FormatError::NoBlocks);
        }
        let area = self.place.0;
        let grid = Grid::of(&area);
        // The later one of two for a block counts, so it has to come first.
        self.block_entities.reverse();
        let place = |&(at, _): &(BlockPos, _)| (grid.number(at.section()), at.index().get());
        self.block_entities.sort_by_key(place);
        self.block_entities.dedup_by_key(|entity| entity.0);
        let states = &self.bounds.states;
        let plain = states
            .find("air")
            .map(|id| states.block(id).default_state());
        let air = plain.or_else(|| states.with_fact(Fact::Air).iter().next());
        Ok(Packing {
            builder: ContentBuilder::new(&area, &self.bounds.memory, self.bounds.spare)
                .map_err(|_| FormatError::MemoryFull)?,
            count: grid.count().unwrap_or(0),
            next: 0,
            entity: 0,
            strange: Strange::default(),
            air: air.unwrap_or(StateId::KEEP),
            numbers: Section::uniform(super::filling::NOTHING),
            blocks: Section::uniform(StateId::KEEP),
            biomes: Section::uniform(BiomeId::KEEP),
            parts: self,
        })
    }
}

impl Packing {
    /// Packs a few sections; `true` when all are done.
    pub fn step(&mut self) -> Result<bool, FormatError> {
        for _ in 0..super::SECTIONS {
            if self.next >= self.count {
                return Ok(true);
            }
            self.pack_section()?;
            self.next += 1;
        }
        Ok(false)
    }

    fn pack_section(&mut self) -> Result<(), FormatError> {
        use super::filling::NOTHING;

        let (parts, strange) = (&mut self.parts, &mut self.strange);
        let at = parts.blocks.grid().section(self.next);
        let entities = parts.block_entities[self.entity..].iter();
        let entities = entities.take_while(|entity| entity.0.section() == at);
        let from = self.entity;
        self.entity += entities.count();
        if !parts.blocks.take(self.next, &mut self.numbers) {
            return Ok(());
        }
        let (names, air) = (&mut parts.block_names, self.air);
        self.blocks.map_from(&mut self.numbers, |number| {
            if number == NOTHING {
                StateId::KEEP
            } else {
                names.find(number, air, strange)
            }
        });

        let has_biomes = parts.biomes.as_mut().is_some_and(|biomes| {
            let grid = biomes.grid();
            if grid.count() == Some(self.count) && biomes.bounds() == parts.blocks.bounds() {
                return biomes.take(self.next, &mut self.numbers);
            }
            let layer = biomes.bounds().min();
            let mut there = at;
            there.y = layer.section().y;
            let found = grid.number(there);
            let is_there = found.is_some_and(|n| biomes.copy(n, &mut self.numbers));
            if is_there {
                // One layer holds for all.
                let layer = layer.index().get() & 0xf00;
                let all = crate::common::section::BlockSet::FULL;
                let source = self.numbers.clone();
                let down = |block: BlockIndex| {
                    BlockIndex::new(layer | block.get() & 0xff).unwrap_or(block)
                };
                self.numbers.fill_from(&all, &source, down, Some);
            }
            is_there
        });
        if has_biomes {
            let names = &mut parts.biome_names;
            self.biomes.map_from(&mut self.numbers, |number| {
                if number == NOTHING {
                    BiomeId::KEEP
                } else {
                    names.find(number, BiomeId::KEEP, strange)
                }
            });
        }
        if strange.is_damaged {
            return Err(FormatError::Damaged);
        }

        let with_data = parts.bounds.states.with_fact(Fact::BlockEntity);
        let entities = parts.block_entities[from..self.entity].iter();
        let entities = entities.map(|(at, data)| BlockEntity {
            block: at.index(),
            data: data.clone(),
        });
        let blocks = &self.blocks;
        let entities = entities.filter(|entity| with_data.contains(blocks.get(entity.block)));
        let entities = entities.collect();
        let biomes = has_biomes.then_some(&mut self.biomes);
        let put = self.builder.put(at, &mut self.blocks, entities, biomes);
        put.map_err(|_| FormatError::MemoryFull)
    }

    /// The clipboard, and what is not as it was in the file. Fails if something has to be
    /// upgraded.
    pub fn finish(self) -> Result<(Clipboard, Strange), FormatError> {
        let version = self.parts.age.file;
        if let Some(outdated) = self.strange.outdated(version, self.parts.outdated) {
            return Err(FormatError::Outdated(outdated));
        }
        let (area, origin) = self.parts.place;
        let clipboard = Clipboard::new(area, origin);
        clipboard.fill(Ok(self.builder.finish()));
        Ok((clipboard, self.strange))
    }
}

/// Whether a value says nothing, as the empty list of items of an empty chest.
fn is_empty(value: &Tag) -> bool {
    match value {
        Tag::List(values) => values.is_empty(),
        Tag::Compound(values) => values.is_empty(),
        _ => false,
    }
}
