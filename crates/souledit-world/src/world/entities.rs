//! Entities between the server's form, lists in which each stands with all that ride it, and ours.

use souledit_core::common::nbt::{Compound, EncodedCompound, Limits, NbtError, Tag, read_named};
use souledit_core::common::pos::ChunkPos;
use souledit_core::world::Entity;
use soulkit_server::sdk::abi::entities::{
    EntityInfo, entity_limits, remove_list_flag, spawn_list_flag, spawn_result,
};
use soulkit_server::sdk::abi::{Aabb, BlockPos, Uuid, Vec3};
use soulkit_server::sdk::{Ctx, Error, ErrorCode, Key, Result, WorldHandle, warn};
use soulkit_server::{trouble, worlds};

use super::block_entities::put_name;

/// The name of the list.
const LIST: &str = "entities";
/// The entities that ride another one, in its data.
const RIDERS: &str = "Passengers";
/// More than a list takes. The data comes from the server itself.
const LIMITS: Limits = Limits::of_bytes(1 << 30);
/// Blocks above and below the middle of the world in which entities are looked for. The server
/// allows boxes of 2048.
const HALF_HEIGHT: f64 = 1020.0;
/// How far an entity is at most from what it rides, with all in between.
const RIDING: f64 = 16.0;

/// All that stand in a loaded chunk of a world whose middle is at height `middle`, players too.
pub fn list(
    ctx: &Ctx<'_>,
    world: WorldHandle,
    chunk: ChunkPos,
    middle: i32,
) -> Result<Vec<EntityInfo>> {
    let area = area(chunk, middle);
    let mut entities = ctx.world(world).entities_in(area, Key::NONE)?;
    // The box also finds those that only reach into it.
    entities.retain(|info| {
        let is_in = |at, min, max| min <= at && at < max;
        is_in(info.pos.x, area.min.x, area.max.x) && is_in(info.pos.z, area.min.z, area.max.z)
    });
    Ok(entities)
}

/// Those of them that the server saves and that do not ride others, with their data.
pub fn read(
    ctx: &Ctx<'_>,
    world: WorldHandle,
    chunk: ChunkPos,
    middle: i32,
) -> Result<Vec<Entity>> {
    read_box(ctx, world, area(chunk, middle))?
        .into_iter()
        .map(taken_apart)
        .collect()
}

fn area(chunk: ChunkPos, middle: i32) -> Aabb {
    let corner = chunk.section(0).bounds().min();
    let [x, y, z] = [corner.x, middle, corner.z].map(f64::from);
    Aabb {
        min: vec3([x, y - HALF_HEIGHT, z]),
        max: vec3([x + 16.0, y + HALF_HEIGHT, z + 16.0]),
    }
}

/// The data of the entities in a box, as the server has it.
fn read_box(ctx: &Ctx<'_>, world: WorldHandle, area: Aabb) -> Result<Vec<Compound>> {
    let most = entity_limits::MAX_LIST_ENTITIES;
    match ctx.world(world).read_entity_list(area, most) {
        Ok(list) => {
            let (_, mut root) = read_named(&*list, LIMITS).map_err(|e| refused(&e))?;
            let Some(Tag::List(entities)) = root.remove(LIST) else {
                return Ok(Vec::new());
            };
            let data = |entity| match entity {
                Tag::Compound(data) => Some(data),
                _ => None,
            };
            Ok(entities.into_iter().filter_map(data).collect())
        }
        // More than one list takes: the lower half and the upper one.
        Err(e) if e.code() == ErrorCode::Limit && area.max.y - area.min.y > 0.01 => {
            let (mut lower, mut upper) = (area, area);
            lower.max.y = f64::midpoint(area.min.y, area.max.y);
            upper.min.y = lower.max.y;
            let mut entities = read_box(ctx, world, lower)?;
            entities.append(&mut read_box(ctx, world, upper)?);
            Ok(entities)
        }
        Err(e) => Err(e),
    }
}

/// Position and id stand beside the data, the type in it.
fn taken_apart(data: Compound) -> Result<Entity> {
    let uuid = id_of(&data).ok_or_else(|| Error::msg("an entity without an id"))?;
    with_id(uuid, data)
}

/// The same for one that has no id yet.
pub(super) fn with_id(uuid: u128, mut data: Compound) -> Result<Entity> {
    let pos = match data.remove("Pos") {
        Some(Tag::List(pos)) => match pos[..] {
            [Tag::Double(x), Tag::Double(y), Tag::Double(z)] => Some([x, y, z]),
            _ => None,
        },
        _ => None,
    };
    data.remove("UUID");
    Ok(Entity {
        uuid,
        pos: pos.ok_or_else(|| Error::msg("an entity without a position"))?,
        data: EncodedCompound::new(&data).map_err(|e| refused(&e))?,
    })
}

/// Removes entities that stood in a chunk with all that ride them, except players. Answers for each
/// what it was, `None` if there is none.
pub fn remove(
    ctx: &Ctx<'_>,
    world: WorldHandle,
    chunk: ChunkPos,
    entities: &[Entity],
    middle: i32,
) -> Vec<Result<Option<Entity>>> {
    let mut here = read_box(ctx, world, area(chunk, middle));
    let remove = |entity: &Entity| {
        let known = here.as_mut().ok().and_then(|here| take(here, entity.uuid));
        let data = match known {
            Some(data) => Some(data),
            None => look_for(ctx, world, entity.uuid)?,
        };
        let Some(data) = data else {
            return match &here {
                Ok(_) => Ok(None),
                Err(e) => Err(Error::new(e.code(), e.to_string())),
            };
        };
        let mut all = Vec::new();
        with_riders(&data, &mut all);
        let removed = taken_apart(data)?;
        for some in all.chunks(entity_limits::MAX_LIST_ENTITIES as usize) {
            ctx.world(world)
                .remove_entity_list(some, remove_list_flag::DISCARD_CONTENTS)?;
        }
        Ok(Some(removed))
    };
    entities.iter().map(remove).collect()
}

/// The data of an entity that is no longer where it was.
fn look_for(ctx: &Ctx<'_>, world: WorldHandle, uuid: u128) -> Result<Option<Compound>> {
    let at = match ctx.entity(Uuid::from_u128(uuid)).location() {
        Ok(place) if worlds::number(place.world) == worlds::number(world) => place.pos,
        Ok(_) => return Ok(None),
        Err(e) if e.code() == ErrorCode::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    // It stands on its own mostly, and what is around it need not be loaded.
    for reach in [0.01, RIDING] {
        let around = Aabb {
            min: vec3([at.x - reach, at.y - reach, at.z - reach]),
            max: vec3([at.x + reach, at.y + reach, at.z + reach]),
        };
        if let Some(data) = take(&mut read_box(ctx, world, around)?, uuid) {
            return Ok(Some(data));
        }
    }
    Ok(None)
}

/// Takes an entity out of those, or out of what rides them.
fn take(entities: &mut Vec<Compound>, uuid: u128) -> Option<Compound> {
    if let Some(place) = entities.iter().position(|data| id_of(data) == Some(uuid)) {
        return Some(entities.swap_remove(place));
    }
    entities.iter().find_map(|data| rider(data, uuid))
}

fn rider(data: &Compound, uuid: u128) -> Option<Compound> {
    riders(data).find_map(|data| {
        let is_it = id_of(data) == Some(uuid);
        if is_it {
            Some(data.clone())
        } else {
            rider(data, uuid)
        }
    })
}

fn riders(data: &Compound) -> impl Iterator<Item = &Compound> {
    let riders = match data.get(RIDERS) {
        Some(Tag::List(riders)) => &riders[..],
        _ => &[],
    };
    riders.iter().filter_map(|rider| match rider {
        Tag::Compound(data) => Some(data),
        _ => None,
    })
}

fn with_riders(data: &Compound, ids: &mut Vec<Uuid>) {
    ids.extend(id_of(data).map(Uuid::from_u128));
    for rider in riders(data) {
        with_riders(rider, ids);
    }
}

/// Adds entities, each with all that ride it. Answers `false` for one if its id is taken or the
/// server refuses it.
pub fn add(ctx: &Ctx<'_>, world: WorldHandle, entities: &[Entity]) -> Vec<Result<bool>> {
    let nowhere = BlockPos { x: 0, y: 0, z: 0 };
    let list = join(entities);
    let spawned = ctx
        .world(world)
        .spawn_entity_list(&list, nowhere, spawn_list_flag::KEEP_UUIDS);
    let error = match spawned {
        Ok(spawned) => {
            let answer = |number: usize| {
                // The entity itself comes before those that ride it.
                let mut of_entity = spawned.iter().filter(|s| s.entry as usize == number);
                match of_entity.next().map(|spawned| spawned.result) {
                    Some(spawn_result::SPAWNED) => Ok(true),
                    Some(spawn_result::NOT_LOADED) => {
                        Err(Error::new(ErrorCode::NotLoaded, "the chunk is not loaded"))
                    }
                    Some(spawn_result::REFUSED) => {
                        trouble::note("adding an entity", &"refused");
                        warn!("the server does not take an entity");
                        Ok(false)
                    }
                    _ => Ok(false),
                }
            };
            return (0..entities.len()).map(answer).collect();
        }
        Err(error) => error,
    };
    // Nothing was added then. The others need not suffer from the one that is wrong.
    let is_about_one = matches!(error.code(), ErrorCode::InvalidArgument | ErrorCode::Limit);
    match entities {
        [_] if is_about_one => {
            trouble::note("adding an entity", &error);
            warn!("the server does not take an entity: {error}");
            vec![Ok(false)]
        }
        [_, _, ..] if is_about_one => {
            let (first, second) = entities.split_at(entities.len() / 2);
            let mut answers = add(ctx, world, first);
            answers.append(&mut add(ctx, world, second));
            answers
        }
        _ => {
            let again = |_| Err(Error::new(error.code(), error.to_string()));
            entities.iter().map(again).collect()
        }
    }
}

/// The entities as a list in the server's form.
fn join(entities: &[Entity]) -> Vec<u8> {
    let bytes: usize = entities.iter().map(|e| e.data.as_bytes().len() + 64).sum();
    let mut data = Vec::with_capacity(bytes + 32);
    // A compound without a name, in it a list of compounds.
    data.extend([10, 0, 0, 9]);
    put_name(&mut data, LIST);
    data.push(10);
    data.extend(u32::try_from(entities.len()).unwrap_or(0).to_be_bytes());
    for entity in entities {
        data.push(9);
        put_name(&mut data, "Pos");
        data.push(6);
        data.extend(3_u32.to_be_bytes());
        for number in entity.pos {
            data.extend(number.to_be_bytes());
        }
        // An id is four numbers, the highest one first.
        data.push(11);
        put_name(&mut data, "UUID");
        data.extend(4_u32.to_be_bytes());
        data.extend(entity.uuid.to_be_bytes());
        // The other entries with the mark that ends the compound.
        data.extend(entity.data.as_bytes());
    }
    data.push(0);
    data
}

fn id_of(data: &Compound) -> Option<u128> {
    let Some(Tag::IntArray(numbers)) = data.get("UUID") else {
        return None;
    };
    let add = |id: u128, number: &i32| id << 32 | u128::from(number.cast_unsigned());
    (numbers.len() == 4).then(|| numbers.iter().fold(0, add))
}

const fn vec3([x, y, z]: [f64; 3]) -> Vec3 {
    Vec3 { x, y, z }
}

fn refused(error: &NbtError) -> Error {
    Error::msg(format!("the data of an entity: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_joined_entity_is_found_again_with_its_riders() {
        let being = |uuid: i32, riders: Vec<Tag>| {
            let mut data = Compound::new();
            data.insert("id", Tag::String("minecraft:pig".to_owned()));
            data.insert("Pos", Tag::List([-7.5, 64.0, 3.25].map(Tag::Double).into()));
            data.insert("UUID", Tag::IntArray(vec![-1, 0, 1, uuid]));
            data.insert(RIDERS, Tag::List(riders));
            data
        };
        let rider = being(2, Vec::new());
        let vehicle = being(1, vec![Tag::Compound(rider.clone())]);
        let entity = taken_apart(vehicle.clone()).unwrap();
        assert_eq!(entity.pos, [-7.5, 64.0, 3.25]);
        let list = join(std::slice::from_ref(&entity));
        let (_, mut root) = read_named(&*list, LIMITS).unwrap();
        let Some(Tag::List(mut list)) = root.remove(LIST) else {
            panic!("no list");
        };
        let Some(Tag::Compound(data)) = list.pop() else {
            panic!("no entity");
        };
        let mut all = Vec::new();
        with_riders(&data, &mut all);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].to_u128(), entity.uuid);
        let mut here = vec![data];
        assert_eq!(take(&mut here, all[1].to_u128()), Some(rider));
        assert_eq!(take(&mut here, entity.uuid), Some(vehicle));
        assert_eq!(take(&mut here, entity.uuid), None);
    }
}
