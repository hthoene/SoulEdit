//! Removing entities by what they are.

use std::fmt::Debug;
use std::sync::Arc;

use super::{EntityOperation, Within};
use crate::common::nbt::{Compound, EncodedCompound, Limits, Tag};
use crate::common::shape::Shape;
use crate::engine::RecordError;
use crate::world::Entity;

/// More than an entity full of full containers takes. The data comes from the server itself.
const LIMITS: Limits = Limits::of_bytes(1 << 30);

/// Which entities go.
pub trait EntityFilter: Debug + Send + Sync {
    /// Whether this one goes, whose data names its type as `id`.
    fn takes(&self, data: &Compound) -> bool;
}

/// Removes entities that stand in a shape, as far as its chunks are loaded.
///
/// Those that ride others are asked about too: what carries them stays if it is not meant, and
/// what is meant stays under a rider that is not, because it could not go alone.
#[derive(Debug)]
pub struct Removal {
    /// Where they stand.
    pub shape: Arc<dyn Shape>,
    /// Which of them go.
    pub filter: Arc<dyn EntityFilter>,
    found: Vec<Entity>,
}

impl Removal {
    /// Removes those the filter takes.
    pub fn new(shape: Arc<dyn Shape>, filter: Arc<dyn EntityFilter>) -> Self {
        Self {
            shape,
            filter,
            found: Vec::new(),
        }
    }

    /// Whether it goes with everything that rides it.
    fn takes_all(&self, data: &Compound) -> bool {
        self.filter.takes(data) && riders(data).all(|rider| self.takes_all(rider))
    }

    /// Those on top of an entity that stays.
    fn dismount(&self, data: &Compound, pos: [f64; 3], gone: &mut Vec<Entity>) {
        for rider in riders(data) {
            let pos = place(rider).unwrap_or(pos);
            if !self.takes_all(rider) {
                self.dismount(rider, pos, gone);
                continue;
            }
            let mut data = rider.clone();
            data.remove("Pos");
            let Some(uuid) = data.remove("UUID").as_ref().and_then(uuid) else {
                continue;
            };
            if let Ok(data) = EncodedCompound::new(&data) {
                gone.push(Entity { uuid, pos, data });
            }
        }
    }
}

impl EntityOperation for Removal {
    fn within(&self) -> Within {
        Within::Loaded(self.shape.bounds())
    }

    fn found(&mut self, entities: Vec<Entity>) {
        self.found = entities;
    }

    fn removed(&mut self) -> Result<Vec<Entity>, RecordError> {
        let mut gone = Vec::new();
        for entity in std::mem::take(&mut self.found) {
            let block = entity.block();
            let is_inside = self.shape.blocks_in(block.section());
            if !is_inside.contains(block.index()) {
                continue;
            }
            let Ok(data) = entity.data.decode(LIMITS) else {
                continue;
            };
            if self.takes_all(&data) {
                gone.push(entity);
            } else {
                self.dismount(&data, entity.pos, &mut gone);
            }
        }
        Ok(gone)
    }

    fn added(&mut self) -> Result<Vec<Entity>, RecordError> {
        Ok(Vec::new())
    }
}

/// The data of those that ride an entity.
fn riders(data: &Compound) -> impl Iterator<Item = &Compound> {
    let riders = match data.get("Passengers") {
        Some(Tag::List(riders)) => riders.as_slice(),
        _ => &[],
    };
    riders.iter().filter_map(|rider| match rider {
        Tag::Compound(rider) => Some(rider),
        _ => None,
    })
}

fn place(data: &Compound) -> Option<[f64; 3]> {
    let Some(Tag::List(place)) = data.get("Pos") else {
        return None;
    };
    match place[..] {
        [Tag::Double(x), Tag::Double(y), Tag::Double(z)] => Some([x, y, z]),
        _ => None,
    }
}

/// An id as the game writes it: four numbers, the highest one first.
fn uuid(tag: &Tag) -> Option<u128> {
    let Tag::IntArray(numbers) = tag else {
        return None;
    };
    (numbers.len() == 4).then(|| {
        let add = |id: u128, &number: &i32| id << 32 | u128::from(number.cast_unsigned());
        numbers.iter().fold(0, add)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::nbt::parse;
    use crate::common::pos::BlockPos;
    use crate::common::shape::Cylinder;

    /// Takes zombies.
    #[derive(Debug)]
    struct Zombies;

    impl EntityFilter for Zombies {
        fn takes(&self, data: &Compound) -> bool {
            data.get("id") == Some(&Tag::String("zombie".into()))
        }
    }

    fn entity(uuid: u128, pos: [f64; 3], data: &str) -> Entity {
        let Ok(Tag::Compound(data)) = parse(data, LIMITS) else {
            panic!("no compound: {data}");
        };
        let data = EncodedCompound::new(&data).unwrap();
        Entity { uuid, pos, data }
    }

    #[test]
    fn what_is_meant_goes_with_or_without_what_carries_it() {
        let shape = Cylinder::new(BlockPos::new(0, 0, 0), [5.0; 2], 60);
        let mut removal = Removal::new(Arc::new(shape), Arc::new(Zombies));
        removal.found(vec![
            entity(1, [0.5, 50.0, 0.5], "{id:zombie}"),
            entity(2, [4.5, 50.0, 4.5], "{id:zombie}"),
            entity(3, [1.5, 50.0, 0.5], "{id:cow}"),
            entity(
                4,
                [2.5, 9.0, 0.5],
                "{id:chicken,Passengers:[{id:zombie,Pos:[2.5d,9.5d,0.5d],UUID:[I;0,1,-1,5],Age:1}]}",
            ),
            entity(5, [2.5, 9.0, 0.5], "{id:zombie,Passengers:[{id:cow}]}"),
            entity(6, [2.5, 9.0, 0.5], "{id:zombie,Passengers:[{id:zombie}]}"),
        ]);
        assert_eq!(
            removal.within(),
            Within::Loaded(removal.shape.bounds()),
            "no chunk is loaded for it"
        );
        let gone = removal.removed().unwrap();
        let ids: Vec<_> = gone.iter().map(|entity| entity.uuid).collect();
        let rider = (1 << 64) | (0xffff_ffff << 32) | 5;
        assert_eq!(ids, [1, rider, 6]);
        assert_eq!(gone[1], entity(rider, [2.5, 9.5, 0.5], "{id:zombie,Age:1}"));
        assert_eq!(removal.added().unwrap(), []);
    }
}
