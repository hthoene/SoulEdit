//! The data of entities: who rides them, and how it changes when they come to another place.

use std::collections::HashMap;

use twox_hash::XxHash3_64;

use crate::common::bytes::{Bytes, put_block};
use crate::common::nbt::{Compound, EncodedCompound, Limits, NbtError, Tag};
use crate::common::pos::{BlockBox, BlockPos};
use crate::common::random::mix;
use crate::common::slant::Pose;
use crate::common::state::Direction;
use crate::world::{Entity, block_at};

/// More than an entity full of full containers takes. The data comes from the server itself, or
/// from a file whose size was checked.
pub(crate) const LIMITS: Limits = Limits::of_bytes(1 << 30);

/// What the game makes itself and does not keep, so that it cannot be copied either.
const FLEETING: [&str; 3] = [
    "minecraft:leash_knot",
    "minecraft:fishing_bobber",
    "minecraft:lightning_bolt",
];

/// Blocks an entity knows by their place.
const PLACES: [&str; 8] = [
    "sleeping_pos",
    "home_pos",
    "hive_pos",
    "flower_pos",
    "bound_pos",
    "anchor_pos",
    "patrol_target",
    "wander_target",
];

/// How an entity stands or hangs at its place.
const HANGING: [&str; 5] = ["Rotation", "Facing", "AttachFace", "facing", "block_pos"];

/// Another place for entities, perhaps turned.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Way {
    /// How they turn.
    pub pose: Pose,
    /// The block they turn around.
    pub from: BlockPos,
    /// Where this block comes to lie.
    pub to: BlockPos,
    /// The box that comes along. Places outside of it stay as they are.
    pub area: BlockBox,
    /// The number that new ids are made of; `None` if they stay the same entities.
    pub ids: Option<u64>,
}

/// Appends entities for [`read`].
pub(crate) fn write(entities: &[Entity], out: &mut Vec<u8>) {
    let count = u32::try_from(entities.len()).unwrap_or(u32::MAX);
    out.extend_from_slice(&count.to_le_bytes());
    for Entity { uuid, pos, data } in entities {
        out.extend_from_slice(&uuid.to_le_bytes());
        out.extend(pos.iter().flat_map(|coordinate| coordinate.to_le_bytes()));
        put_block(out, data.as_bytes());
    }
}

/// Reads what [`write`] has written. `None` if it makes no sense.
pub(crate) fn read(bytes: &mut Bytes<'_>) -> Option<Vec<Entity>> {
    let mut entities = Vec::new();
    for _ in 0..bytes.u32()? {
        let uuid = bytes.u128()?;
        let mut pos = [0.0; 3];
        for coordinate in &mut pos {
            *coordinate = bytes.array().map(f64::from_le_bytes)?;
        }
        let data = EncodedCompound::from_bytes(bytes.block()?, LIMITS).ok()?;
        entities.push(Entity { uuid, pos, data });
    }
    Some(entities)
}

/// The data of those that ride an entity.
pub(crate) fn riders(data: &Compound) -> impl Iterator<Item = &Compound> {
    let riders = match data.get("Passengers") {
        Some(Tag::List(riders)) => riders.as_slice(),
        _ => &[],
    };
    riders.iter().filter_map(|rider| match rider {
        Tag::Compound(rider) => Some(rider),
        _ => None,
    })
}

/// The same to change them.
pub(crate) fn riders_mut(data: &mut Compound) -> impl Iterator<Item = &mut Compound> {
    let riders = match data.get_mut("Passengers") {
        Some(Tag::List(riders)) => riders.as_mut_slice(),
        _ => &mut [],
    };
    riders.iter_mut().filter_map(|rider| match rider {
        Tag::Compound(rider) => Some(rider),
        _ => None,
    })
}

/// Puts a rider somewhere.
pub(crate) fn set_place(data: &mut Compound, pos: [f64; 3]) {
    data.insert("Pos", doubles(pos));
}

/// Where a rider is.
pub(crate) fn place(data: &Compound) -> Option<[f64; 3]> {
    three(data.get("Pos")?)
}

/// Puts riders on what carries them if they are somewhere else, as in files whose places are
/// counted differently.
pub(crate) fn gather_riders(data: &mut Compound, pos: [f64; 3]) {
    const FAR: f64 = 64.0;
    for rider in riders_mut(data) {
        let own = place(rider);
        let is_far = |own: [f64; 3]| own.iter().zip(pos).any(|(own, at)| (own - at).abs() > FAR);
        if own.is_some_and(is_far) {
            set_place(rider, pos);
        }
        gather_riders(rider, own.filter(|&own| !is_far(own)).unwrap_or(pos));
    }
}

/// Three numbers of a list.
pub(crate) fn three(tag: &Tag) -> Option<[f64; 3]> {
    let Tag::List(numbers) = tag else {
        return None;
    };
    match numbers[..] {
        [Tag::Double(x), Tag::Double(y), Tag::Double(z)] => Some([x, y, z]),
        _ => None,
    }
}

/// The counterpart of [`three`].
pub(crate) fn doubles(numbers: [f64; 3]) -> Tag {
    Tag::List(numbers.map(Tag::Double).to_vec())
}

/// An id as the game writes it: four numbers, the highest one first.
pub(crate) fn uuid(tag: &Tag) -> Option<u128> {
    let Tag::IntArray(numbers) = tag else {
        return None;
    };
    (numbers.len() == 4).then(|| {
        let add = |id: u128, &number: &i32| id << 32 | u128::from(number.cast_unsigned());
        numbers.iter().fold(0, add)
    })
}

/// The counterpart of [`uuid`].
pub(crate) fn ints(uuid: u128) -> Tag {
    let bytes = uuid.to_be_bytes();
    let numbers = bytes.as_chunks().0.iter();
    Tag::IntArray(numbers.map(|&four| i32::from_be_bytes(four)).collect())
}

/// Whether an entity can be copied.
pub(crate) fn can_be_copied(entity: &Entity) -> bool {
    let data = entity.data.decode(LIMITS);
    data.is_ok_and(|data| !FLEETING.iter().any(|&kind| is(&data, kind)))
}

fn is(data: &Compound, kind: &str) -> bool {
    matches!(data.get("id"), Some(Tag::String(id)) if id == kind)
}

/// A new id for a copy of an entity: random, but the same for the same number.
fn new_id(seed: u64, old: u128) -> u128 {
    #[allow(clippy::cast_possible_truncation, reason = "both halves are used")]
    let (high, low) = ((old >> 64) as u64, old as u64);
    let first = mix(mix(seed ^ high).wrapping_add(low));
    let second = mix(first ^ seed.rotate_left(32));
    let id = u128::from(first) << 64 | u128::from(second);
    // The bits that mark a random id.
    id & !(0xf << 76) & !(3 << 62) | 4 << 76 | 2 << 62
}

/// An id made of the data of an entity, as the two numbers of versions before 1.16.
pub(crate) fn id_of(data: &[u8]) -> [i64; 2] {
    let id = new_id(XxHash3_64::oneshot(data), data.len() as u128);
    let bytes = id.to_be_bytes();
    let (high, low) = bytes.split_at(8);
    [high, low].map(|half| half.iter().fold(0, |all, &byte| all << 8 | i64::from(byte)))
}

/// An entity as it is `now`, brought back to where it was `before`: it keeps what it holds.
pub(crate) fn brought_back(before: &Entity, now: &Entity) -> Result<Entity, NbtError> {
    let known = before.data.decode(LIMITS)?;
    let mut data = now.data.decode(LIMITS)?;
    for name in PLACES.iter().chain(&HANGING) {
        match known.get(name) {
            Some(tag) => {
                data.insert(*name, tag.clone());
            }
            None => {
                data.remove(name);
            }
        }
    }
    let by = std::array::from_fn(|axis| before.pos[axis] - now.pos[axis]);
    move_riders(&mut data, by);
    Ok(Entity {
        uuid: now.uuid,
        pos: before.pos,
        data: EncodedCompound::new(&data)?,
    })
}

fn move_riders(data: &mut Compound, by: [f64; 3]) {
    for rider in riders_mut(data) {
        if let Some(at) = place(rider) {
            set_place(rider, std::array::from_fn(|axis| at[axis] + by[axis]));
        }
        move_riders(rider, by);
    }
}

impl Way {
    /// The entities at their new place.
    pub fn take(&self, entities: &[Entity]) -> Result<Vec<Entity>, NbtError> {
        let decoded = entities.iter().map(|entity| entity.data.decode(LIMITS));
        let mut data = decoded.collect::<Result<Vec<_>, _>>()?;
        let mut ids = HashMap::new();
        if let Some(seed) = self.ids {
            for (entity, data) in entities.iter().zip(&data) {
                ids.insert(entity.uuid, new_id(seed, entity.uuid));
                note_riders(data, seed, &mut ids);
            }
        }
        let all = entities.iter().zip(&mut data).map(|(entity, data)| {
            let pos = self.point(entity.pos);
            self.change(data, (entity.pos, pos), &ids);
            Ok(Entity {
                uuid: ids.get(&entity.uuid).copied().unwrap_or(entity.uuid),
                pos,
                data: EncodedCompound::new(data)?,
            })
        });
        all.collect()
    }

    fn point(&self, at: [f64; 3]) -> [f64; 3] {
        let (from, to) = (corner(self.from), corner(self.to));
        if self.pose == Pose::IDENTITY {
            // Without a detour, so that nothing is rounded.
            return std::array::from_fn(|axis| at[axis] + (to[axis] - from[axis]));
        }
        let turned = self
            .pose
            .vector(std::array::from_fn(|axis| at[axis] - (from[axis] + 0.5)));
        std::array::from_fn(|axis| turned[axis] + (to[axis] + 0.5))
    }

    /// Changes the data of an entity that comes from one place to another, and of those that ride
    /// it.
    fn change(
        &self,
        data: &mut Compound,
        (old, pos): ([f64; 3], [f64; 3]),
        ids: &HashMap<u128, u128>,
    ) {
        if let Some(motion) = data.get("Motion").and_then(three) {
            data.insert("Motion", doubles(self.pose.vector(motion)));
        }
        if let Some(Tag::List(view)) = data.get("Rotation")
            && let [Tag::Float(yaw), Tag::Float(pitch)] = view[..]
        {
            let view = self.pose.view([yaw, pitch]).map(Tag::Float);
            data.insert("Rotation", Tag::List(view.to_vec()));
        }
        let around = [
            Direction::South,
            Direction::West,
            Direction::North,
            Direction::East,
        ];
        let hung_at = hangs_at(data, old, around);
        self.turn_side(data, "Facing", &Direction::ALL);
        self.turn_side(data, "AttachFace", &Direction::ALL);
        self.turn_side(data, "facing", &around);
        if data.get("block_pos").is_some() {
            // At an angle it is at the edge of a block, so its block says more than its place.
            let at = match self.pose.slant() {
                Some(_) => self.block(hung_at),
                None => hangs_at(data, pos, around),
            };
            data.insert("block_pos", block(at));
        }
        for name in PLACES {
            if let Some(at) = data.get(name).and_then(place_of)
                && self.area.contains(at)
            {
                data.insert(name, block(self.block(at)));
            }
        }
        self.change_leash(data, ids);
        for rider in riders_mut(data) {
            let old = place(rider);
            let own = old.map_or(pos, |at| self.point(at));
            if rider.get("Pos").is_some() {
                set_place(rider, own);
            }
            let known = rider.get("UUID").and_then(uuid);
            if let Some(new) = known.and_then(|old| ids.get(&old)) {
                rider.insert("UUID", ints(*new));
            }
            self.change(rider, (old.unwrap_or(pos), own), ids);
        }
    }

    /// Turns a side that is stored as its number in `sides`. One that would not be among them
    /// stays.
    fn turn_side(&self, data: &mut Compound, name: &str, sides: &[Direction]) {
        let Some(&Tag::Byte(number)) = data.get(name) else {
            return;
        };
        let side = usize::try_from(number).ok().and_then(|at| sides.get(at));
        let turned = side.map(|&side| self.pose.turn().direction(side));
        let turned = turned.and_then(|side| sides.iter().position(|&s| s == side));
        if let Some(number) = turned.and_then(|at| i8::try_from(at).ok()) {
            data.insert(name, Tag::Byte(number));
        }
    }

    /// Whoever is led by somebody that does not come along is let loose; otherwise the game drops
    /// a second lead for the copy.
    fn change_leash(&self, data: &mut Compound, ids: &HashMap<u128, u128>) {
        let is_same = self.ids.is_none();
        let holder = match data.get("leash") {
            None => return,
            Some(Tag::Compound(holder)) => {
                let old = holder.get("UUID").and_then(uuid);
                let new = old.and_then(|old| ids.get(&old));
                new.map(|&new| Tag::Compound(Compound::from_iter([("UUID".into(), ints(new))])))
            }
            Some(knot) => {
                let at = place_of(knot).filter(|&at| self.area.contains(at));
                at.map(|at| block(self.block(at)))
            }
        };
        if let Some(holder) = holder {
            data.insert("leash", holder);
        } else if !is_same {
            data.remove("leash");
        }
    }

    fn block(&self, at: BlockPos) -> BlockPos {
        let BlockPos { x, y, z } = self.from;
        let offset = [
            at.x.wrapping_sub(x),
            at.y.wrapping_sub(y),
            at.z.wrapping_sub(z),
        ];
        self.to.offset(self.pose.offset(offset))
    }
}

fn note_riders(data: &Compound, seed: u64, ids: &mut HashMap<u128, u128>) {
    for rider in riders(data) {
        if let Some(old) = rider.get("UUID").and_then(uuid) {
            ids.insert(old, new_id(seed, old));
        }
        note_riders(rider, seed, ids);
    }
}

/// The block whose side something hangs at that stands at `pos`. Files may name another one, and
/// a mirrored painting with an even number of blocks has its middle on the other side.
fn hangs_at(data: &Compound, pos: [f64; 3], around: [Direction; 4]) -> BlockPos {
    let mut pos = pos;
    if is(data, "minecraft:painting")
        && let Some(&Tag::Byte(facing)) = data.get("facing")
        && let Some(facing) = usize::try_from(facing).ok()
    {
        // The middle lies on an edge then, half a block to the left and above.
        let is_edge = |at: f64| (at - at.round()).abs() < 0.25;
        let left = around[(facing + 3) % 4].offset();
        for (at, step) in pos.iter_mut().zip([left[0], 1, left[2]]) {
            if step != 0 && is_edge(*at) {
                *at -= 0.5 * f64::from(step);
            }
        }
    }
    block_at(pos)
}

fn corner(at: BlockPos) -> [f64; 3] {
    [at.x, at.y, at.z].map(f64::from)
}

fn block(at: BlockPos) -> Tag {
    Tag::IntArray(vec![at.x, at.y, at.z])
}

fn place_of(tag: &Tag) -> Option<BlockPos> {
    match tag {
        Tag::IntArray(at) => match at[..] {
            [x, y, z] => Some(BlockPos::new(x, y, z)),
            _ => None,
        },
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::nbt::parse;
    use crate::common::state::{Axis, Turn};

    fn entity(uuid: u128, pos: [f64; 3], data: &str) -> Entity {
        let Ok(Tag::Compound(data)) = parse(data, LIMITS) else {
            panic!("no compound: {data}");
        };
        let data = EncodedCompound::new(&data).unwrap();
        Entity { uuid, pos, data }
    }

    fn way(turn: Turn, ids: Option<u64>) -> Way {
        Way {
            pose: turn.into(),
            from: BlockPos::new(0, 0, 0),
            to: BlockPos::new(100, 10, 0),
            area: BlockBox::new(BlockPos::new(-20, -20, -20), BlockPos::new(20, 20, 20)),
            ids,
        }
    }

    #[test]
    fn a_quarter_turn_takes_place_view_and_wall_along() {
        let frame = entity(
            1,
            [3.5, 1.5, 0.031_25],
            "{id:\"minecraft:item_frame\",Facing:3b,block_pos:[I;3,1,0],Rotation:[0f,0f],Motion:[1d,0d,0d]}",
        );
        let quarter = Turn::around(Axis::Y, 1);
        let turned = &way(quarter, None).take(&[frame]).unwrap()[0];
        // From three blocks east to three blocks south, from facing south to facing west.
        let expected = entity(
            1,
            [100.968_75, 11.5, 3.5],
            "{id:\"minecraft:item_frame\",Facing:4b,block_pos:[I;100,11,3],Rotation:[90f,0f],Motion:[0d,0d,1d]}",
        );
        assert_eq!(*turned, expected);
    }

    #[test]
    fn a_wide_painting_hangs_right_in_every_turn_and_mirror() {
        // Two blocks wide, one high, on the wall north of it: from the block 3 to the one east.
        let painting = entity(
            1,
            [4.0, 1.5, 0.031_25],
            "{id:\"minecraft:painting\",facing:0b,block_pos:[I;3,1,0]}",
        );
        let block_of = |turn| {
            let turned = &way(turn, None)
                .take(std::slice::from_ref(&painting))
                .unwrap()[0];
            let data = turned.data.decode(LIMITS).unwrap();
            place_of(data.get("block_pos").unwrap()).unwrap()
        };
        assert_eq!(block_of(Turn::IDENTITY), BlockPos::new(103, 11, 0));
        // It covers the blocks 3 and 4 west of the middle now; still the left one counts.
        assert_eq!(block_of(Turn::mirror(Axis::X)), BlockPos::new(96, 11, 0));
        assert_eq!(
            block_of(Turn::around(Axis::Y, 1)),
            BlockPos::new(100, 11, 3)
        );
        assert_eq!(block_of(Turn::around(Axis::Y, 2)), BlockPos::new(97, 11, 0));
    }

    #[test]
    fn at_an_angle_a_frame_stays_with_its_block() {
        let frame = entity(
            1,
            [4.5, 1.5, 0.031_25],
            "{id:\"minecraft:item_frame\",Facing:3b,block_pos:[I;4,1,0]}",
        );
        let mut way = way(Turn::IDENTITY, None);
        way.pose = Pose::around(Axis::Y, 60.0);
        let turned = &way.take(&[frame]).unwrap()[0];
        let data = turned.data.decode(LIMITS).unwrap();
        // Four blocks east become two east and three and a half south.
        let hangs = data.get("block_pos").and_then(place_of);
        assert_eq!(hangs, Some(BlockPos::new(102, 11, 3)));
        assert_eq!(data.get("Facing"), Some(&Tag::Byte(4)));
    }

    #[test]
    fn copies_get_ids_of_their_own_and_stay_together() {
        let id = |number: u128| ints(number);
        let horse = format!(
            "{{id:horse,Passengers:[{{id:cow,Pos:[1d,2d,3d],UUID:{}}}],leash:{{UUID:{}}}}}",
            id(2),
            id(3)
        );
        let all = [
            entity(1, [1.0, 1.0, 3.0], &horse),
            entity(3, [0.5; 3], "{id:cow,leash:[I;1,1,1]}"),
            entity(4, [0.5; 3], &format!("{{id:cow,leash:{{UUID:{}}}}}", id(9))),
            entity(5, [0.5; 3], "{id:cow,leash:[I;90,1,1]}"),
        ];
        let copies = |seed| way(Turn::IDENTITY, Some(seed)).take(&all).unwrap();
        let (one, other) = (copies(1), copies(2));
        assert_eq!(one, copies(1));
        let data = |entity: &Entity| entity.data.decode(LIMITS).unwrap();
        let rider = |entity: &Entity| {
            let data = data(entity);
            let rider = riders(&data).next().unwrap();
            assert_eq!(place(rider), Some([101.0, 12.0, 3.0]));
            uuid(rider.get("UUID").unwrap()).unwrap()
        };
        let mut ids: Vec<_> = all
            .iter()
            .chain(&one)
            .chain(&other)
            .map(|e| e.uuid)
            .collect();
        ids.extend([2, rider(&one[0]), rider(&other[0])]);
        let count = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), count);

        let Some(Tag::Compound(holder)) = data(&one[0]).remove("leash") else {
            panic!("it is not led any more");
        };
        assert_eq!(holder.get("UUID").and_then(uuid), Some(one[1].uuid));
        assert_eq!(
            data(&one[1]).get("leash"),
            Some(&block(BlockPos::new(101, 11, 1)))
        );
        assert_eq!(data(&one[2]).get("leash"), None);
        assert_eq!(data(&one[3]).get("leash"), None);

        // Those that are only moved stay who they are.
        let moved = way(Turn::IDENTITY, None).take(&all).unwrap();
        assert!(moved.iter().map(|e| e.uuid).eq([1, 3, 4, 5]));
        assert!(data(&moved[2]).get("leash").is_some());
    }
}
