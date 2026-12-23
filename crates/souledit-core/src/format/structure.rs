//! The structure files of the game's structure blocks: a palette and a list of blocks, each with
//! its place. Positions that are not in the list are left alone when it is placed.

use super::load::Source;
use super::parts::{Header, Parts};
use super::save::Out;
use super::view::{Numbering, View};
use super::{Format, FormatError, PIECE, Reads, Writer, Writes};
use crate::common::nbt::{Compound, Event, Limits, Tag};
use crate::common::pos::BlockIndex;
use crate::common::state::{DataVersion, StateId};
use crate::entity::{doubles, three};
use crate::world::Entity;

/// The format.
pub const STRUCTURE: Format = Format {
    names: &["structure", "nbt"],
    extension: "nbt",
    keeps_biomes: false,
    keeps_entities: true,
    recognises: |outline| {
        let has_palette = outline.has("palette") || outline.has("palettes");
        has_palette && outline.has("size") && outline.has("blocks")
    },
    read: |outline| {
        let size = outline.three("size").ok_or(FormatError::Damaged)?;
        if size.contains(&0) || outline.length("blocks") == 0 {
            return Err(FormatError::NoBlocks);
        }
        Ok(Header {
            size: size.map(|size| u32::try_from(size).unwrap_or(0)),
            corner: [0; 3],
            offset: [0; 3],
            version: DataVersion(outline.int("DataVersion").unwrap_or(0)),
            entities: outline.length("entities"),
            is_relative: true,
            content: Box::new(Reading::default()),
        })
    },
    write: Some(Writer {
        root: "",
        begin: |view| Ok(Box::new(Writing::new(view)?)),
    }),
};

/// An entry of a list may take so much memory while it is read.
const ENTRY: Limits = Limits::of_bytes(16 << 20);

/// Reads the content of a file.
#[derive(Debug, Default)]
struct Reading {
    /// States with a number so far.
    states: i64,
    /// Palettes that have begun, if there are several to choose from. The first one counts.
    palettes: u32,
    /// The entry of the list of blocks that has begun.
    block: Option<Block>,
}

#[derive(Debug, Default)]
struct Block {
    at: [i32; 3],
    /// How many of its three coordinates are known.
    known: usize,
    state: Option<i32>,
    data: Option<Compound>,
}

impl Reads for Reading {
    fn step(&mut self, stream: &mut Source, parts: &mut Parts) -> Result<bool, FormatError> {
        let end = stream.position() + PIECE as u64;
        while stream.position() < end {
            if !stream.skip(PIECE as u64)? {
                return Ok(false);
            }
            let outside = stream.path().len();
            let Some(event) = stream.next_event()? else {
                return Ok(true);
            };
            if event == Event::End {
                if stream.path() == "blocks"
                    && let Some(block) = self.block.take()
                {
                    block.put(parts)?;
                }
                continue;
            }
            // What begins is part of the path by now.
            let path = stream.path().get(..outside).unwrap_or_default();
            match (path, event) {
                ("palettes", Event::List { .. }) => self.palettes += 1,
                ("palette", Event::Compound(_)) => {
                    let state = stream.compound(ENTRY)?;
                    self.name(&state, parts)?;
                }
                ("palettes/", Event::Compound(_)) if self.palettes == 1 => {
                    let state = stream.compound(ENTRY)?;
                    self.name(&state, parts)?;
                }
                ("entities", Event::Compound(_)) => {
                    let mut entity = stream.compound(ENTRY)?;
                    let pos = entity.remove("pos").as_ref().and_then(three);
                    if let Some(Tag::Compound(data)) = entity.remove("nbt") {
                        parts.entity(pos, None, data)?;
                    }
                }
                ("blocks", Event::Compound(_)) => self.block = Some(Block::default()),
                ("blocks/", event) => {
                    let Some(block) = &mut self.block else {
                        continue;
                    };
                    match event {
                        Event::Value(name, Tag::Int(state)) if &*name == "state" => {
                            block.state = Some(state);
                        }
                        Event::Compound(name) if &*name == "nbt" => {
                            block.data = Some(stream.compound(ENTRY)?);
                        }
                        Event::Numbers { name, numbers } if &*name == "pos" => {
                            let mut bytes = [0; 12];
                            if numbers.size == 4 && stream.read(&mut bytes)? == bytes.len() {
                                for (at, bytes) in block.at.iter_mut().zip(bytes.as_chunks().0) {
                                    *at = i32::from_be_bytes(*bytes);
                                }
                                block.known = 3;
                            }
                        }
                        _ => {}
                    }
                }
                ("blocks//pos", Event::Value(_, Tag::Int(at))) => {
                    if let Some(block) = &mut self.block
                        && let Some(into) = block.at.get_mut(block.known)
                    {
                        *into = at;
                        block.known += 1;
                    }
                }
                _ => {}
            }
        }
        Ok(false)
    }
}

impl Reading {
    fn name(&mut self, state: &Compound, parts: &mut Parts) -> Result<(), FormatError> {
        let Some(Tag::String(name)) = state.get("Name") else {
            return Err(FormatError::Damaged);
        };
        let mut text = name.clone();
        if let Some(Tag::Compound(properties)) = state.get("Properties") {
            let mut open = '[';
            for (key, value) in properties.iter() {
                let Tag::String(value) = value else {
                    return Err(FormatError::Damaged);
                };
                text.push(open);
                text.push_str(key);
                text.push('=');
                text.push_str(value);
                open = ',';
            }
            if open == ',' {
                text.push(']');
            }
        }
        parts.name_block(self.states, &text)?;
        self.states += 1;
        Ok(())
    }
}

impl Block {
    fn put(self, parts: &mut Parts) -> Result<(), FormatError> {
        let state = self.state.filter(|_| self.known == 3);
        parts.block(self.at, state.ok_or(FormatError::Damaged)?.into())?;
        let data = self.data;
        data.map_or(Ok(()), |data| parts.block_entity(self.at, None, data))
    }
}

/// Writes the content of a file.
#[derive(Debug)]
struct Writing {
    blocks: Numbering,
    /// Those still to be written, the next one last.
    entities: Vec<Entity>,
    stage: Stage,
    /// The next section.
    next: usize,
}

#[derive(Clone, Copy, Debug)]
enum Stage {
    Head,
    Entities,
    Palette,
    Blocks,
}

impl Writing {
    fn new(view: &View) -> Result<Self, FormatError> {
        Ok(Self {
            blocks: view.numbering(None)?,
            entities: Vec::new(),
            stage: Stage::Head,
            next: 0,
        })
    }

    fn head(&mut self, view: &View, out: &mut Out) -> Result<(), FormatError> {
        let version = view.states.data_version().0;
        out.value("DataVersion", &Tag::Int(version))?;
        out.value("size", &ints(view.size.map(u32::cast_signed)))?;
        self.entities = view.entities()?;
        self.entities.reverse();
        out.compounds("entities", self.entities.len())?;
        Ok(())
    }

    fn entity(entity: &Entity, out: &mut Out) -> Result<(), FormatError> {
        let block = entity.block();
        out.value("pos", &doubles(entity.pos))?;
        out.value("blockPos", &ints([block.x, block.y, block.z]))?;
        out.encoded("nbt", &entity.data)?;
        out.end()?;
        Ok(())
    }

    fn palette(&self, view: &View, out: &mut Out) -> Result<(), FormatError> {
        out.compounds("palette", self.blocks.values.len())?;
        for &number in &self.blocks.values {
            let state = StateId::new(number.into()).unwrap_or(StateId::KEEP);
            let Some(block) = view.states.block_of(state) else {
                return Err(FormatError::NoRoom);
            };
            let properties = block.properties().iter().map(|property| {
                let value = block.value(state, property).unwrap_or_default();
                (property.name().into(), Tag::String(value.to_owned()))
            });
            let properties: Compound = properties.collect();
            if !properties.is_empty() {
                out.value("Properties", &Tag::Compound(properties))?;
            }
            out.value("Name", &Tag::String(block.name().to_owned()))?;
            out.end()?;
        }
        let count = usize::try_from(view.content()?.blocks()).map_err(|_| FormatError::NoRoom)?;
        out.compounds("blocks", count)?;
        Ok(())
    }
}

impl Writes for Writing {
    fn step(&mut self, view: &View, out: &mut Out) -> Result<bool, FormatError> {
        self.stage = match self.stage {
            Stage::Head => {
                self.head(view, out)?;
                Stage::Entities
            }
            Stage::Entities => {
                for _ in 0..super::ENTITIES {
                    let Some(entity) = self.entities.pop() else {
                        self.stage = Stage::Palette;
                        break;
                    };
                    Self::entity(&entity, out)?;
                }
                return Ok(false);
            }
            Stage::Palette => {
                self.palette(view, out)?;
                Stage::Blocks
            }
            Stage::Blocks => return self.blocks(view, out),
        };
        Ok(false)
    }
}

impl Writing {
    /// Writes the blocks of the next section.
    fn blocks(&mut self, view: &View, out: &mut Out) -> Result<bool, FormatError> {
        // An empty section costs nothing, one with blocks is enough for a step.
        for _ in 0..super::SECTIONS {
            if self.next >= view.sections() {
                return Ok(true);
            }
            self.next += 1;
            let Some((packed, corner)) = view.section(self.next - 1)? else {
                continue;
            };
            let mut entities = packed.entities.iter().collect::<Vec<_>>();
            entities.sort_by_key(|entity| entity.block.get());
            let mut entities = entities.into_iter().peekable();
            for block in BlockIndex::all() {
                let state = packed.blocks.get(block);
                if state == StateId::KEEP {
                    continue;
                }
                let at = view.place(corner.section().block(block));
                out.value("pos", &ints(at))?;
                out.value("state", &Tag::Int(self.blocks.of(state.get()).into()))?;
                if let Some(entity) = entities.next_if(|entity| entity.block == block) {
                    out.encoded("nbt", &entity.data)?;
                }
                out.end()?;
            }
            break;
        }
        Ok(false)
    }
}

fn ints(three: [i32; 3]) -> Tag {
    Tag::List(three.map(Tag::Int).to_vec())
}
