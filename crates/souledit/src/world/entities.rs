//! Entities between the server's form and ours.

use souledit_core::common::nbt::{Compound, EncodedCompound, Limits, NbtError, Tag, read_named};
use souledit_core::common::pos::ChunkPos;
use souledit_core::world::Entity;
use soulkit_server::sdk::abi::entities::{EntityInfo, SpawnSpec, prop};
use soulkit_server::sdk::abi::inventories::{Holder, holder};
use soulkit_server::sdk::abi::{Aabb, BlockPos, Str, Uuid, Vec3, item_stack, size_of};
use soulkit_server::sdk::{Ctx, Error, ErrorCode, Key, Result, WorldHandle, raw, warn};

/// More than an entity full of full containers takes. The data comes from the server itself.
const LIMITS: Limits = Limits::of_bytes(1 << 30);
/// Blocks above and below the middle of the world in which entities are looked for. The server
/// allows boxes of 2048.
const HALF_HEIGHT: f64 = 1020.0;
const PLAYER: &str = "minecraft:player";

/// All that stand in a loaded chunk of a world whose middle is at height `middle`.
pub fn list(
    ctx: &Ctx<'_>,
    world: WorldHandle,
    chunk: ChunkPos,
    middle: i32,
) -> Result<Vec<EntityInfo>> {
    let corner = chunk.section(0).bounds().min();
    let [x, y, z] = [corner.x, middle, corner.z].map(f64::from);
    let area = Aabb {
        min: vec3([x, y - HALF_HEIGHT, z]),
        max: vec3([x + 16.0, y + HALF_HEIGHT, z + 16.0]),
    };
    let mut entities =
        raw::values(|out| raw::entities::in_box(ctx, world, area, Key::NONE.raw(), out))?;
    // The box also finds those that only reach into it.
    entities.retain(|info| without_data(info).chunk() == chunk);
    Ok(entities)
}

/// Those of them that edits may touch and that do not ride others, with their data.
pub fn read(
    ctx: &Ctx<'_>,
    world: WorldHandle,
    chunk: ChunkPos,
    middle: i32,
) -> Result<Vec<Entity>> {
    let mut entities = Vec::new();
    for info in list(ctx, world, chunk, middle)? {
        if !is_left_alone(ctx, info.uuid)? && is_none(raw::entities::vehicle(ctx, info.uuid))? {
            entities.push(Entity {
                data: data_of(ctx, info.uuid)?,
                ..without_data(&info)
            });
        }
    }
    Ok(entities)
}

fn without_data(info: &EntityInfo) -> Entity {
    Entity {
        uuid: info.uuid.to_u128(),
        pos: [info.pos.x, info.pos.y, info.pos.z],
        data: EncodedCompound::empty(),
    }
}

/// Removes an entity with all that ride it. Answers what it was, `None` if there is none.
pub fn remove(ctx: &Ctx<'_>, world: WorldHandle, uuid: u128) -> Result<Option<Entity>> {
    let uuid = Uuid::from_u128(uuid);
    let Some(place) = found(raw::entities::location(ctx, uuid))? else {
        return Ok(None);
    };
    let entity = Entity {
        uuid: uuid.to_u128(),
        pos: [place.pos.x, place.pos.y, place.pos.z],
        data: data_of(ctx, uuid)?,
    };
    let mut all = vec![uuid];
    let mut next = 0;
    while let Some(&one) = all.get(next) {
        for rider in raw::values(|out| raw::entities::passengers(ctx, one, out))? {
            if !is_left_alone(ctx, rider)? {
                all.push(rider);
            }
        }
        next += 1;
    }
    for &one in all.iter().rev() {
        empty(ctx, world, one)?;
        raw::entities::remove(ctx, one)?;
    }
    Ok(Some(entity))
}

/// Takes the contents out of a chest minecart or boat, which the server would drop when it is
/// removed. This also rolls and empties what a loot table still promises.
fn empty(ctx: &Ctx<'_>, world: WorldHandle, uuid: Uuid) -> Result<()> {
    let holder = Holder {
        size: size_of::<Holder>(),
        kind: holder::ENTITY,
        entity: uuid,
        pos: BlockPos { x: 0, y: 0, z: 0 },
        world,
        container: 0,
    };
    let slots = match raw::inventories::holder_size(ctx, &holder) {
        Ok(slots) => slots,
        // It is no such entity.
        Err(e) if e.code() == ErrorCode::InvalidArgument => return Ok(()),
        Err(e) => return Err(e),
    };
    let nothing = vec![item_stack::EMPTY; usize::try_from(slots).unwrap_or(0)];
    raw::inventories::set_slots(ctx, &holder, 0, &nothing)
}

/// Adds an entity with all that ride it. `false` if its id is taken or the server refuses it.
pub fn add(ctx: &Ctx<'_>, world: WorldHandle, entity: &Entity) -> Result<bool> {
    let uuid = Uuid::from_u128(entity.uuid);
    if found(raw::entities::kind(ctx, uuid))?.is_some() {
        return Ok(false);
    }
    let mut data = entity.data.decode(LIMITS).map_err(|e| refused(&e))?;
    let Some(Tag::String(kind)) = data.remove("id") else {
        return Ok(false);
    };
    let Ok(kind) = Key::of(&kind) else {
        return Ok(false);
    };
    data.insert("UUID", Tag::IntArray(ints(entity.uuid)));
    let text = data.to_string();
    let spec = SpawnSpec {
        size: size_of::<SpawnSpec>(),
        kind: kind.raw(),
        pos: vec3(entity.pos),
        yaw: 0.0,
        pitch: 0.0,
        nbt: Str::new(&text),
    };
    match raw::entities::spawn(ctx, world, &spec) {
        Ok(_) => Ok(true),
        Err(e) if e.code() == ErrorCode::InvalidArgument => {
            warn!("the server does not take an entity back: {e}");
            Ok(false)
        }
        Err(e) => Err(e),
    }
}

/// The data of an entity as we keep it.
fn data_of(ctx: &Ctx<'_>, uuid: Uuid) -> Result<EncodedCompound> {
    let (_, mut data) =
        read_named(&*raw::entities::nbt_bytes(ctx, uuid)?, LIMITS).map_err(|e| refused(&e))?;
    let kind = Key::from_raw(raw::entities::kind(ctx, uuid)?);
    strip(&mut data, &kind.name()?);
    EncodedCompound::new(&data).map_err(|e| refused(&e))
}

/// Position and id stand beside the data, the type in it.
fn strip(data: &mut Compound, kind: &str) {
    data.remove("Pos");
    data.remove("UUID");
    data.insert("id", Tag::String(kind.into()));
}

/// An id as the game writes it: four numbers, the highest one first.
fn ints(uuid: u128) -> Vec<i32> {
    let bytes = uuid.to_be_bytes();
    let (numbers, _) = bytes.as_chunks::<4>();
    numbers
        .iter()
        .map(|&four| i32::from_be_bytes(four))
        .collect()
}

/// Whether edits never touch an entity: a player, or an NPC, which belongs to a plugin and is not
/// saved.
fn is_left_alone(ctx: &Ctx<'_>, uuid: Uuid) -> Result<bool> {
    // Only NPCs have this property.
    match raw::entities::get(ctx, uuid, prop::NPC_AI) {
        Ok(_) => return Ok(true),
        Err(e) if e.code() == ErrorCode::InvalidArgument => {}
        Err(e) => return Err(e),
    }
    Ok(Key::from_raw(raw::entities::kind(ctx, uuid)?).name()? == PLAYER)
}

fn is_none<T>(result: Result<T>) -> Result<bool> {
    found(result).map(|found| found.is_none())
}

fn found<T>(result: Result<T>) -> Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(e) if e.code() == ErrorCode::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

const fn vec3([x, y, z]: [f64; 3]) -> Vec3 {
    Vec3 { x, y, z }
}

fn refused(error: &NbtError) -> Error {
    Error::new(ErrorCode::Other, format!("the data of an entity: {error}"))
}
