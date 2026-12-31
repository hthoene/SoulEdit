//! The generator of a world: chunks apart from it, features and structures planned beside it. The
//! only place that uses the areas of the server.

use std::sync::Mutex;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::thread;
use std::time::Duration;

use souledit_core::common::nbt::{Compound, EncodedCompound, Tag, read_named};
use souledit_core::common::pos::{BlockBox, BlockPos, ChunkPos};
use souledit_core::common::section::SectionContent;
use souledit_core::common::state::StateId;
use souledit_core::op::{Generated, MOST_COPIED, Planned, Planner, Terrain, Trouble};
use souledit_core::world::Entity;
use soulkit_server::sdk::abi::BlockPos as Pos;
use soulkit_server::sdk::abi::worldgen::area_limits;
use soulkit_server::sdk::area::{
    Area, AreaChunks, AreaCopy, AreaOptions, AreaUpdates, Feature, Placement, StructureStart,
};
use soulkit_server::sdk::chunk::ChunkRead;
use soulkit_server::sdk::{Error, ErrorCode, Owner, Result, World, WorldHandle, raw, scheduler};
use soulkit_server::target::by_target;

use super::block_entities::{LIMITS, split, take_position};
use super::chunks::{self, Buffers};
use super::entities::with_id;

/// How long the generator works before somebody can cancel. In the WASM build the worlds wait.
const SLICE: Duration = by_target(Duration::from_millis(50), Duration::from_millis(1));

/// How long a worker waits for the world's thread before it looks whether the edit was cancelled. In
/// the WASM build that thread runs only once the worker has returned.
const PATIENCE: Duration = by_target(Duration::from_millis(100), Duration::ZERO);

/// The generator of a world of the server, with what other plugins add to it, but without the
/// populators of the plugin that asks.
#[derive(Clone, Copy, Debug)]
pub struct Generator(pub WorldHandle);

/// Chunks that it makes.
#[derive(Debug)]
struct Chunks {
    area: Area,
    buffers: Buffers,
}

/// What is planned.
#[derive(Debug)]
enum Thing {
    Feature,
    /// It starts in the chunk, and is laid out once this is known.
    Structure(ChunkPos, Option<StructureStart>),
}

/// Plans it on a copy of the world.
#[derive(Debug)]
struct Plans {
    world: WorldHandle,
    id: String,
    thing: Thing,
    /// The copy, once it is there.
    area: Option<Area>,
    /// Its chunks.
    chunks: Option<AreaChunks>,
    /// Where it comes from, once it is ordered.
    copied: Option<Mutex<Receiver<Result<Area>>>>,
}

impl Terrain for Generator {
    fn generate(
        &self,
        area: BlockBox,
        seed: Option<i64>,
    ) -> std::result::Result<Box<dyn Generated>, Trouble> {
        // What the plugin itself puts into new chunks is not what the generator makes.
        let options = AreaOptions::new().without_own_populators();
        let options = seed.map_or(options, |seed| options.seed(seed));
        let area = World(self.0).open_area(chunks_of(&area), options);
        if area.as_ref().is_err_and(|e| e.code() == ErrorCode::Busy) {
            // The edit asks again.
            thread::sleep(PATIENCE);
        }
        Ok(Box::new(Chunks {
            area: area.map_err(|e| trouble(&e))?,
            buffers: Buffers::default(),
        }))
    }

    fn feature(&self, id: &str) -> Box<dyn Planner> {
        self.plans(id, Thing::Feature)
    }

    fn structure(&self, id: &str, start: ChunkPos) -> Box<dyn Planner> {
        self.plans(id, Thing::Structure(start, None))
    }
}

impl Generator {
    fn plans(self, id: &str, thing: Thing) -> Box<dyn Planner> {
        Box::new(Plans {
            world: self.0,
            id: id.to_owned(),
            thing,
            area: None,
            chunks: None,
            copied: None,
        })
    }
}

impl Generated for Chunks {
    fn go_on(&mut self) -> std::result::Result<[u32; 2], Trouble> {
        let progress = beside_callbacks(|| self.area.generate(SLICE));
        let progress = progress.map_err(|e| trouble(&e))?;
        Ok([progress.done, progress.total])
    }

    fn read(
        &mut self,
        chunk: ChunkPos,
        into: &mut [SectionContent],
    ) -> std::result::Result<(), Trouble> {
        let what = ChunkRead::new().block_entities();
        let read = chunks::read_from(into, what, &mut self.buffers, |heights, what, found| {
            self.area.read_chunk(chunk.x, chunk.z, heights, what, found)
        });
        read.map_err(|e| trouble(&e))?;
        split(self.buffers.block_entities(), into).map_err(|e| Trouble::Failed(e.to_string()))
    }

    fn entities(&self, chunk: ChunkPos) -> std::result::Result<Vec<Entity>, Trouble> {
        // The safe call would take the list apart into a form that is not ours.
        let list = raw::worldgen::area_entities(self.area.handle(), chunk.x, chunk.z);
        let list = list.map_err(|e| trouble(&e))?;
        let (_, mut root) =
            read_named(&*list, LIMITS).map_err(|e| Trouble::Failed(e.to_string()))?;
        let Some(Tag::List(entities)) = root.remove("entities") else {
            return Ok(Vec::new());
        };
        let own = |tag| match tag {
            Tag::Compound(data) => Some(data),
            _ => None,
        };
        // Different ones in every chunk.
        let first =
            u128::from(chunk.x.cast_unsigned()) << 96 | u128::from(chunk.z.cast_unsigned()) << 64;
        numbered(first, entities.into_iter().filter_map(own))
    }

    fn unsettled(&self, chunk: ChunkPos) -> std::result::Result<Vec<BlockPos>, Trouble> {
        unsettled(&self.area, chunk)
    }
}

impl Planner for Plans {
    fn lay_out(&mut self) -> std::result::Result<Option<BlockBox>, Trouble> {
        let Thing::Structure(at, start) = &mut self.thing else {
            return Ok(None);
        };
        let place = (at.x, at.z);
        let laid_out = beside_callbacks(|| World(self.world).structure_start(&self.id, place));
        let laid_out = laid_out.map_err(|e| trouble(&e))?;
        let AreaChunks { x, z, width, depth } = laid_out.chunks();
        let bounds = laid_out.bounds();
        *start = Some(laid_out);
        let end = |low: i32, count: u32| low.saturating_add_unsigned(count.saturating_sub(1));
        let (low, high) = (
            ChunkPos::new(x, z),
            ChunkPos::new(end(x, width), end(z, depth)),
        );
        Ok(Some(BlockBox::new(
            low.section(bounds.min.y >> 4).bounds().min(),
            high.section(bounds.max.y >> 4).bounds().max(),
        )))
    }

    fn copy(&mut self, area: BlockBox) -> std::result::Result<bool, Trouble> {
        let Some(copied) = &mut self.copied else {
            let (sender, copied) = channel();
            let (world, chunks) = (self.world, chunks_of(&area));
            let copy = scheduler::run_on(Owner::World(world), 0, move |ctx| {
                // Nobody waits for it any more if the edit was cancelled; then it is freed.
                let _ = sender.send(ctx.world(world).copy_area(chunks, AreaCopy::new()));
                Ok(())
            });
            copy.map_err(|e| trouble(&e))?;
            self.chunks = Some(chunks);
            self.copied = Some(Mutex::new(copied));
            return Ok(false);
        };
        let Ok(receiver) = copied.get_mut() else {
            return Err(Trouble::Failed("a worker has panicked".to_owned()));
        };
        let area = match receiver.recv_timeout(PATIENCE) {
            Ok(area) => area,
            Err(RecvTimeoutError::Timeout) => return Ok(false),
            Err(RecvTimeoutError::Disconnected) => Err(ErrorCode::NotFound.into()),
        };
        self.copied = None;
        self.area = Some(area.map_err(|e| trouble(&e))?);
        Ok(true)
    }

    fn plan(&mut self, at: BlockPos, seed: u64) -> std::result::Result<Planned, Trouble> {
        let Some(area) = &mut self.area else {
            return Err(Trouble::NotLoaded);
        };
        let seed = seed.cast_signed();
        let placed = match &mut self.thing {
            Thing::Feature => {
                let origin = Pos {
                    x: at.x,
                    y: at.y,
                    z: at.z,
                };
                let feature = Feature::configured(&self.id);
                area.feature(&feature, origin, seed)
            }
            Thing::Structure(_, start) => {
                let start = start.take().ok_or(Trouble::NoStart)?;
                area.structure(start, seed, 0)
            }
        };
        planned(placed.map_err(|e| trouble(&e))?)
    }

    fn unsettled(&self) -> std::result::Result<Vec<BlockPos>, Trouble> {
        let (Some(area), Some(chunks)) = (&self.area, self.chunks) else {
            return Ok(Vec::new());
        };
        let mut all = Vec::new();
        for (x, z) in chunks.iter() {
            all.extend(unsettled(area, ChunkPos::new(x, z))?);
        }
        Ok(all)
    }
}

/// Calls the generator here, or, if it calls plugins and so refuses a callback, which background
/// work is to the server, on a thread of its own.
fn beside_callbacks<T: Send>(mut work: impl FnMut() -> Result<T> + Send) -> Result<T> {
    match work() {
        Err(e) if e.code() == ErrorCode::WrongOwner => {}
        done => return done,
    }
    thread::scope(|scope| {
        let named = thread::Builder::new().name("souledit-terrain".to_owned());
        // There are no threads in the sandbox.
        let thread = named
            .spawn_scoped(scope, work)
            .map_err(|_| Error::new(ErrorCode::Unsupported, "no thread for the generator"))?;
        let panicked = |_| Err(Error::msg("the generator has panicked"));
        thread.join().unwrap_or_else(panicked)
    })
}

fn chunks_of(area: &BlockBox) -> AreaChunks {
    let (min, max) = (area.min().section(), area.max().section());
    AreaChunks {
        x: min.x,
        z: min.z,
        width: max.x.abs_diff(min.x) + 1,
        depth: max.z.abs_diff(min.z) + 1,
    }
}

/// What an error means.
fn trouble(error: &Error) -> Trouble {
    match error.code() {
        ErrorCode::Unsupported => Trouble::Missing,
        ErrorCode::Denied => Trouble::Denied,
        ErrorCode::WorldUnsupported => Trouble::NoGenerator,
        ErrorCode::NotFound => Trouble::WorldGone,
        ErrorCode::UnknownKey => Trouble::Unknown,
        ErrorCode::CannotStart => Trouble::NoStart,
        ErrorCode::Limit => Trouble::TooLarge,
        ErrorCode::Busy => Trouble::Busy,
        ErrorCode::NotLoaded => Trouble::NotLoaded,
        _ => Trouble::Failed(error.to_string()),
    }
}

/// The blocks of a chunk that the server would let react when it becomes part of the world.
fn unsettled(area: &Area, chunk: ChunkPos) -> std::result::Result<Vec<BlockPos>, Trouble> {
    let updates = area.updates(chunk.x, chunk.z).map_err(|e| trouble(&e))?;
    let AreaUpdates {
        marks,
        block_ticks,
        fluid_ticks,
        ..
    } = updates;
    let all = marks.into_iter().chain(block_ticks).chain(fluid_ticks);
    Ok(all.map(|at| BlockPos::new(at.x, at.y, at.z)).collect())
}

/// A plan in our form.
fn planned(placement: Placement) -> std::result::Result<Planned, Trouble> {
    let failed = |e: souledit_core::common::nbt::NbtError| Trouble::Failed(e.to_string());
    let ours = |data: soulkit_server::sdk::nbt::Compound| {
        read_named(&*data.to_bytes(), LIMITS).map(|(_, data)| data)
    };
    let blocks = placement
        .blocks
        .iter()
        .filter_map(|(at, state)| Some((BlockPos::new(at.x, at.y, at.z), StateId::new(state.0)?)));
    let mut block_entities = Vec::with_capacity(placement.block_entities.len());
    for data in placement.block_entities {
        let mut data = ours(data).map_err(failed)?;
        if let Some(at) = take_position(&mut data) {
            block_entities.push((at, EncodedCompound::new(&data).map_err(failed)?));
        }
    }
    let entities = placement.entities.into_iter().map(ours);
    let entities: std::result::Result<Vec<_>, _> = entities.collect();
    Ok(Planned {
        blocks: blocks.collect(),
        block_entities,
        entities: numbered(0, entities.map_err(failed)?.into_iter())?,
    })
}

/// Entities that have no ids yet, with different ones from `first` on.
fn numbered(
    first: u128,
    entities: impl Iterator<Item = Compound>,
) -> std::result::Result<Vec<Entity>, Trouble> {
    let entities = (first..).zip(entities).map(|(id, data)| with_id(id, data));
    let entities: Result<Vec<_>> = entities.collect();
    entities.map_err(|e| Trouble::Failed(e.to_string()))
}

const _: () = assert!(MOST_COPIED == area_limits::MAX_COPY as usize);
