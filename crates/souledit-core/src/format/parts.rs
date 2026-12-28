//! What a format reads: sizes and versions from the outline, then blocks, names and block entities
//! in the order of the file.

use std::collections::HashSet;
use std::sync::Arc;

use super::commands::{has_commands, is_of_operators};
use super::filling::Filling;
use super::numbered::Numbered;
use super::palette::{Palette, Strange};
use super::{FormatError, LeftOut, Reads};
use crate::clipboard::{Clipboard, ContentBuilder, Grid, Missing, Room};
use crate::common::biome::{BiomeId, BiomeTable};
use crate::common::nbt::{Compound, EncodedCompound, Tag};
use crate::common::pos::{BlockBox, BlockIndex, BlockPos};
use crate::common::section::{BlockEntity, Section};
use crate::common::state::{Block, DataVersion, Fact, StateId, StateTable};
use crate::engine::Permit;
use crate::entity::{LIMITS, gather_riders, uuid};
use crate::upgrade::{Origin, Upgraders, ancient, has_name};
use crate::world::Entity;

/// Farther away no block lies, whatever a file says. Leaves room to calculate.
pub(super) const FARTHEST: u32 = 1 << 30;

/// Since this version blocks have names; before it their numbers have to be known.
const OLDEST: DataVersion = DataVersion(1451);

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
    /// Whether the blocks have the numbers they had before Minecraft 1.13 instead of names.
    pub has_numbers: bool,
    /// How many entities there are.
    pub entities: u64,
    /// Whether the places of entities are always counted from the lowest corner.
    pub is_relative: bool,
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
    /// Where the clipboard goes, and what of the file has to wait.
    pub room: Room,
    /// The largest volume.
    pub max_volume: u64,
    /// The most block entities.
    pub max_block_entities: u64,
    /// The most entities. If a file has more, all of them are left out.
    pub max_entities: u64,
    /// Who upgrades files of older versions.
    pub upgraders: Option<Upgraders>,
    /// Whether everything that could run commands stays out.
    pub without_commands: bool,
}

/// An entity as an older version has written it.
#[derive(Debug)]
pub struct OldEntity {
    pub pos: [f64; 3],
    pub data: EncodedCompound,
}

/// The content of a file as far as it was read.
#[derive(Debug)]
pub struct Parts {
    /// The numbers of the blocks.
    pub blocks: Filling,
    /// The numbers of the biomes, if there are any; one layer if it holds for all heights.
    pub biomes: Option<Filling>,
    /// The rest of the blocks as long as they are numbers of the game.
    pub numbered: Option<Numbered>,
    bounds: Bounds,
    /// The box and what lies where it is pasted.
    place: (BlockBox, BlockPos),
    origin: Origin,
    block_names: Palette<StateId>,
    biome_names: Palette<BiomeId>,
    /// Without data if it could not be upgraded.
    pub block_entities: Vec<(BlockPos, EncodedCompound)>,
    /// Those still to be upgraded.
    pub old_entities: Vec<OldEntity>,
    entities: Vec<Entity>,
    /// Their ids.
    ids: HashSet<u128>,
    /// A number for one without an id; all lower ones are taken.
    next_id: u128,
    /// What does not come along.
    pub left_out: LeftOut,
    /// Names that nobody knows here, as far as they are known before the blocks are packed.
    pub strange: Strange,
    /// Whether there are fences, stairs and the like that do not join the blocks beside them yet.
    pub is_unjoined: bool,
    /// Whether the data of some blocks or entities is of an older version than the blocks.
    has_ancient: bool,
    /// How many stacks of blocks have got names.
    pub named: usize,
    is_relative: bool,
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

impl OldEntity {
    fn bytes(&self) -> usize {
        size_of::<Self>() + self.data.as_bytes().len()
    }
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

impl Bounds {
    fn allow(&self, volume: u64) -> Result<(), FormatError> {
        let most = self.max_volume;
        let is_allowed = volume <= most;
        is_allowed
            .then_some(())
            .ok_or(FormatError::TooLarge { volume, most })
    }
}

impl Parts {
    /// Nothing yet of a file. Fails if it is too large.
    pub fn new(header: &Header, bounds: Bounds) -> Result<Self, FormatError> {
        let place = header.place().ok_or(FormatError::Damaged)?;
        bounds.allow(place.0.volume())?;
        let upgraders = bounds.upgraders.as_ref();
        let now = bounds.states.data_version();
        if header.version < OLDEST && !header.has_numbers {
            return Err(FormatError::TooOld(header.version));
        }
        if header.version < now && upgraders.is_none() {
            return Err(FormatError::NotUpgraded);
        }
        let most = bounds.max_entities;
        let left_out = LeftOut {
            too_many: (header.entities > most).then_some([header.entities, most]),
            ..LeftOut::default()
        };
        let blocks = Filling::new(place.0, bounds.room.clone())?;
        let numbered = header.has_numbers.then(|| Numbered::new(&blocks));
        Ok(Self {
            blocks,
            numbered: numbered.transpose()?,
            biomes: None,
            place,
            origin: Origin::new(header.version, now, upgraders.map(|by| &by.by)),
            block_names: Palette::default(),
            biome_names: Palette::default(),
            block_entities: Vec::new(),
            old_entities: Vec::new(),
            entities: Vec::new(),
            ids: HashSet::new(),
            next_id: 1,
            left_out,
            strange: Strange::default(),
            is_unjoined: false,
            has_ancient: false,
            named: 0,
            is_relative: header.is_relative,
            permit: bounds.room.memory.take(0),
            bounds,
        })
    }

    /// The box and what lies where it is pasted.
    pub const fn place(&self) -> (BlockBox, BlockPos) {
        self.place
    }

    /// Fails if so many blocks are too many, for files that can name a place several times.
    pub fn allow(&self, volume: u64) -> Result<(), FormatError> {
        self.bounds.allow(volume)
    }

    /// Whether the file is of a newer version than the server.
    pub fn is_newer(&self) -> bool {
        self.origin.version() > self.bounds.states.data_version()
    }

    /// The version it comes from and who upgrades it, if that has to be done.
    pub fn upgrade(&self) -> Option<(Origin, Upgraders)> {
        let upgraders = self.bounds.upgraders.as_ref();
        let is_old = self.origin.is_old();
        is_old.then(|| Some((self.origin.clone(), upgraders?.clone())))?
    }

    /// What a file with numbers has besides the kinds of its blocks.
    pub fn numbers(&mut self) -> Result<&mut Numbered, FormatError> {
        self.numbered.as_mut().ok_or(FormatError::Damaged)
    }

    /// The states of this server.
    pub const fn states(&self) -> &Arc<StateTable> {
        &self.bounds.states
    }

    /// The data of a block or an entity as it goes to the server, and its version if that is
    /// another one than that of the file.
    pub fn recognised(&self, data: &EncodedCompound) -> (Option<DataVersion>, EncodedCompound) {
        let old = || {
            let old = data.decode(LIMITS).ok().filter(has_name)?;
            ancient::recognised(old).ok()
        };
        match self.has_ancient.then(old).flatten() {
            Some((version, data)) => (Some(version), data),
            None => (None, data.clone()),
        }
    }

    /// How many block entities and entities are to be upgraded.
    pub const fn records(&self) -> usize {
        self.block_entities.len() + self.old_entities.len()
    }

    /// Gives a block state the next number.
    pub fn number_state(&mut self, state: StateId) -> Result<u16, FormatError> {
        self.block_names.add(state)
    }

    /// All blocks have names now, after so many stacks. Forgets data that is a part of its block.
    pub fn have_names(&mut self, stacks: usize) {
        self.named = stacks;
        self.block_entities.retain(|(_, data)| !data.is_empty());
    }

    /// Names the number of a block state.
    pub fn name_block(&mut self, number: i64, text: &str) -> Result<(), FormatError> {
        let states = &self.bounds.states;
        self.block_names.name(number, text, &self.origin, states)
    }

    /// Names the number of a biome.
    pub fn name_biome(&mut self, number: i64, text: &str) -> Result<(), FormatError> {
        let biomes = &self.bounds.biomes;
        self.biome_names.name(number, text, &self.origin, biomes)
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
        let biomes = Filling::new(area, self.bounds.room.clone())?;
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
        if let Some(id) = data.remove("id").or(id) {
            data.insert("id", id);
        }
        let most = self.bounds.max_block_entities;
        if self.block_entities.len() as u64 >= most {
            return Err(FormatError::TooManyBlockEntities { most });
        }
        self.has_ancient |= self.numbered.is_some() && has_name(&data);
        let data = EncodedCompound::new(&data)?;
        let bytes = data.as_bytes().len() + size_of::<(BlockPos, EncodedCompound)>();
        self.reserve(bytes)?;
        self.block_entities.push((at, data));
        Ok(())
    }

    /// Puts the upgraded data of a block entity in place of the old.
    pub fn renew(
        &mut self,
        number: usize,
        data: Option<EncodedCompound>,
    ) -> Result<(), FormatError> {
        self.left_out.block_entities += u64::from(data.is_none());
        let data = data.unwrap_or_else(EncodedCompound::empty);
        let Some((_, old)) = self.block_entities.get_mut(number) else {
            return Ok(());
        };
        let bytes = [old.as_bytes().len(), data.as_bytes().len()];
        *old = data;
        self.exchange(bytes)
    }

    /// The same for an entity.
    pub fn renew_entity(
        &mut self,
        number: usize,
        data: Option<EncodedCompound>,
    ) -> Result<(), FormatError> {
        self.left_out.entities += u64::from(data.is_none());
        let data = data.unwrap_or_else(EncodedCompound::empty);
        let Some(entity) = self.old_entities.get_mut(number) else {
            return Ok(());
        };
        let bytes = [entity.data.as_bytes().len(), data.as_bytes().len()];
        entity.data = data;
        self.exchange(bytes)
    }

    fn exchange(&mut self, [old, new]: [usize; 2]) -> Result<(), FormatError> {
        self.permit.shrink(old);
        self.reserve(new)
    }

    /// Takes one of the old entities, which is upgraded now.
    pub fn take_upgraded(&mut self, number: usize) -> Result<(), FormatError> {
        let Some(entity) = self.old_entities.get_mut(number) else {
            return Ok(());
        };
        let data = std::mem::replace(&mut entity.data, EncodedCompound::empty());
        let pos = entity.pos;
        self.permit.shrink(data.as_bytes().len());
        if data.is_empty() {
            return Ok(());
        }
        self.add_entity(pos, data.decode(LIMITS)?)
    }

    /// Takes memory for what is no section; these can wait on disk.
    fn reserve(&mut self, bytes: usize) -> Result<(), FormatError> {
        let room = &self.bounds.room;
        while !self.permit.grow(bytes, room.spare) {
            if !self.blocks.put_away(None)? {
                let is_taken = room.take_list(&mut self.permit, bytes);
                return is_taken.then_some(()).ok_or(FormatError::MemoryFull);
            }
        }
        Ok(())
    }

    /// Takes an entity that stands at `pos`, counted from the lowest corner. Its type can stand in
    /// the data as `id` or be given.
    pub fn entity(
        &mut self,
        pos: Option<[f64; 3]>,
        id: Option<Tag>,
        mut data: Compound,
    ) -> Result<(), FormatError> {
        // More than the outline has promised are none.
        let count = self.entities.len() + self.old_entities.len();
        if self.left_out.too_many.is_some() || count as u64 >= self.bounds.max_entities {
            return Ok(());
        }
        let pos = pos.filter(|pos| pos.iter().all(|at| at.is_finite()));
        let pos = pos.ok_or(FormatError::Damaged)?;
        let area = self.place.0;
        let corner = [area.min().x, area.min().y, area.min().z].map(f64::from);
        // Some editors write where an entity stood in the world.
        let is_inside = |at: [f64; 3]| {
            let mut sides = at.iter().zip(area.size());
            sides.all(|(&at, size)| (-1.0..=f64::from(size) + 1.0).contains(&at))
        };
        let from_corner = std::array::from_fn(|axis| pos[axis] - corner[axis]);
        let is_absolute = !self.is_relative && !is_inside(pos) && is_inside(from_corner);
        let pos = if is_absolute {
            pos
        } else {
            std::array::from_fn(|axis| pos[axis] + corner[axis])
        };
        if let Some(id) = data.remove("id").or(id) {
            data.insert("id", id);
        }
        data.remove("Pos");
        if self.origin.is_old() {
            self.has_ancient |= self.numbered.is_some() && has_name(&data);
            let data = EncodedCompound::new(&data)?;
            let entity = OldEntity { pos, data };
            self.reserve(entity.bytes())?;
            self.old_entities.push(entity);
            return Ok(());
        }
        self.add_entity(pos, data)
    }

    /// Takes the data of an entity as this server has it.
    fn add_entity(&mut self, pos: [f64; 3], mut data: Compound) -> Result<(), FormatError> {
        if self.bounds.without_commands && has_commands(&data) {
            self.left_out.with_commands[1] += 1;
            return Ok(());
        }
        let known = data.remove("UUID").as_ref().and_then(uuid);
        // Copies get ids of their own. This one is only to tell it from the others here.
        let own = known.filter(|&id| self.ids.insert(id));
        let uuid = own.unwrap_or_else(|| {
            while !self.ids.insert(self.next_id) {
                self.next_id += 1;
            }
            self.next_id
        });
        gather_riders(&mut data, pos);
        let entity = Entity {
            uuid,
            pos,
            data: EncodedCompound::new(&data)?,
        };
        self.reserve(entity.bytes())?;
        self.entities.push(entity);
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
            builder: ContentBuilder::new(&area, self.bounds.room.clone()).map_err(full)?,
            count: grid.count().unwrap_or(0),
            next: 0,
            entity: 0,
            strange: std::mem::take(&mut self.strange),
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
            let looks_through = self.parts.bounds.without_commands;
            let entity = self.entity;
            self.pack_section()?;
            self.next += 1;
            if looks_through && self.entity > entity {
                // That takes longer than the rest.
                break;
            }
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
        if !parts.blocks.take(self.next, &mut self.numbers)? {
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

        let has_biomes = if let Some(biomes) = &mut parts.biomes {
            let grid = biomes.grid();
            let layer = biomes.bounds().min();
            let mut there = at;
            there.y = layer.section().y;
            let is_whole =
                grid.count() == Some(self.count) && biomes.bounds() == parts.blocks.bounds();
            let is_there = if is_whole {
                biomes.take(self.next, &mut self.numbers)?
            } else if let Some(number) = grid.number(there) {
                biomes.copy(number, &mut self.numbers)?
            } else {
                false
            };
            if is_there && !is_whole {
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
        } else {
            false
        };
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
        let entities = entities.filter(|(_, data)| !data.is_empty());
        let entities = entities.map(|(at, data)| BlockEntity {
            block: at.index(),
            data: data.clone(),
        });
        let blocks = &self.blocks;
        let entities = entities.filter(|entity| with_data.contains(blocks.get(entity.block)));
        let mut entities: Vec<_> = entities.collect();
        for entity in &mut entities {
            let states = &parts.bounds.states;
            let state = blocks.get(entity.block);
            entity.data = parts.origin.for_block(state, states, &entity.data)?;
        }
        if parts.bounds.without_commands {
            let count = entities.len();
            entities.retain(|entity| !could_run(&parts.bounds.states, blocks, entity));
            strange.with_commands += (count - entities.len()) as u64;
        }
        let biomes = has_biomes.then_some(&mut self.biomes);
        let put = self.builder.put(at, &mut self.blocks, entities, biomes);
        put.map_err(full)
    }

    /// The clipboard, and what is not as it was in the file.
    pub fn finish(self) -> Result<(Clipboard, Strange), FormatError> {
        let (area, origin) = self.parts.place;
        let clipboard = Clipboard::new(area, origin);
        let content = self.builder.finish(self.parts.entities);
        clipboard.fill(Ok(content.map_err(full)?));
        Ok((clipboard, self.strange))
    }
}

/// Whether the data of a block could run commands. What nobody can read could.
fn could_run(states: &StateTable, blocks: &Section, entity: &BlockEntity) -> bool {
    let block = states.block_of(blocks.get(entity.block)).map(Block::name);
    let data = entity.data.decode(LIMITS);
    block.is_some_and(is_of_operators) || data.map_or(true, |data| has_commands(&data))
}

/// Why a clipboard does not take more.
pub(super) fn full(missing: Missing) -> FormatError {
    match missing {
        Missing::FileFull => FormatError::DiskFull,
        Missing::Disk(kind) => FormatError::Io(kind.into()),
        _ => FormatError::MemoryFull,
    }
}
