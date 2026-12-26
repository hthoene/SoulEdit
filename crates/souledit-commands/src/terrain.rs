//! What commands have in common that use the generator of a world.

use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;

use souledit_core::common::pos::{BlockBox, ChunkPos};
use souledit_core::common::tables::Placeable;
use souledit_core::engine::{End, Summary, Updates};
use souledit_core::op::{self, Places, Planner, Planning, Terrain, Trouble};
use soulkit::command::{Caller, Fault, Kind, Offers};
use soulkit::message::{Message, Tone};

use crate::edit::{finished, grouped};
use crate::limits::{Limit, Limits};
use crate::{Answer, Call, Failure, Outcome, SoulEdit, Tell};

/// So many chunks around its own one a feature may reach.
pub const AROUND_FEATURE: u32 = 1;

/// A structure starts in its chunk and may reach that many more, about as in the game.
const AROUND_STRUCTURE: u32 = 9;

/// A feature or structure of the server or a data pack by its id: `geode`, `mod:rock`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OneThing {
    /// Trees, geodes, ores.
    Feature,
    /// Villages, temples.
    Structure,
}

impl OneThing {
    fn known(self, placeable: &Placeable) -> &[Box<str>] {
        match self {
            Self::Feature => &placeable.features,
            Self::Structure => &placeable.structures,
        }
    }

    fn unknown(self, id: &str) -> Message {
        Message::new(match self {
            Self::Feature => "common.terrain.unknown-feature",
            Self::Structure => "common.terrain.unknown-structure",
        })
        .arg(id)
    }

    /// Plans it at the placement position and puts it there.
    pub fn place(self, call: &Call<'_>, id: String) -> Answer {
        let world = call.world()?;
        let at = call.placement(&world)?;
        call.inside(world.clone(), Arc::new(BlockBox::new(at, at)))?;
        let terrain = terrain(call, &world)?;
        let (planner, around) = match self {
            Self::Feature => (terrain.feature(&id), AROUND_FEATURE),
            Self::Structure => {
                let start = ChunkPos::new(at.x >> 4, at.z >> 4);
                (terrain.structure(&id, start), AROUND_STRUCTURE)
            }
        };
        let planning = planning(call, &world, (planner, around), Places::At(at))?;
        let (operation, entities, outcome) = planning.into_operation();
        let region = call.inside(world, Arc::new(operation.bounds()))?;
        call.may_wait(call.sender)?;
        let mut edit = call.new_edit(region, operation)?;
        edit.entities = Some(entities);
        edit.updates.get_or_insert(settling(&outcome));
        let is_recorded = edit.recording.is_some();
        let trouble = self.trouble(call, id, outcome);
        edit.tell = Some(Tell::new(move |summary| {
            if let Some(trouble) = trouble(summary) {
                return vec![trouble];
            }
            let mut lines = finished(summary, false, is_recorded);
            if summary.entities > 0 {
                let count = grouped(summary.entities);
                lines.push(Message::new("common.terrain.entities").arg(count));
            }
            lines
        }));
        Ok(Outcome::Edit(edit))
    }

    /// Finds out why there is nothing of it, once the edit is over.
    pub fn trouble(
        self,
        call: &Call<'_>,
        id: String,
        outcome: Arc<op::Outcome>,
    ) -> impl FnOnce(&Summary) -> Option<Message> + Send + 'static {
        let limits = call.limits();
        move |summary| {
            let what = match outcome.trouble.get() {
                Some(Trouble::Unknown) => self.unknown(&id),
                Some(trouble) => why(trouble, &limits),
                None if summary.end == End::Done && outcome.placed.load(Relaxed) == 0 => {
                    Message::new("common.terrain.no-room").arg(id)
                }
                None => return None,
            };
            Some(what.tone(Tone::Error))
        }
    }
}

impl Kind<SoulEdit> for OneThing {
    type Value = String;

    fn parse(&self, text: &str, caller: &dyn Caller<SoulEdit>) -> Result<String, Fault> {
        let name = text.to_ascii_lowercase();
        let is_id = |c: char| c.is_ascii_alphanumeric() || "_-./:".contains(c);
        let id = if name.contains(':') {
            name
        } else {
            format!("minecraft:{name}")
        };
        let context = caller.own().context.as_ref();
        let known = context.map_or(&[][..], |context| self.known(&context.placeable));
        // An older server does not tell them.
        let is_known = known.is_empty() || known.iter().any(|known| **known == *id);
        if text.is_empty() || !text.chars().all(is_id) || !is_known {
            return Err(Fault::all(text, self.unknown(text)));
        }
        Ok(id)
    }

    fn suggest(&self, caller: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
        let Some(context) = caller.own().context.as_ref() else {
            return;
        };
        for id in self.known(&context.placeable) {
            offers.add(id.strip_prefix("minecraft:").unwrap_or(id));
        }
    }

    fn explain(&self) -> Message {
        Message::new(match self {
            Self::Feature => "common.kind.feature",
            Self::Structure => "common.kind.structure",
        })
    }
}

/// Lets the blocks react that the generator has left to the world.
pub fn settling(outcome: &op::Outcome) -> Updates {
    Updates::Unsettled(Arc::clone(&outcome.unsettled))
}

/// The generator of a loaded world.
pub fn terrain(call: &Call<'_>, world: &str) -> Result<Arc<dyn Terrain>, Failure> {
    let gone = || Message::new("common.edit.world-gone").arg(world).into();
    call.host.terrain(world).ok_or_else(gone)
}

/// How things are planned with the limits of the sender. A planner comes with the chunks it needs
/// around each place.
pub fn planning(
    call: &Call<'_>,
    world: &str,
    (planner, around): (Box<dyn Planner>, u32),
    places: Places,
) -> Result<Planning, Failure> {
    let gone = || Message::new("common.edit.world-gone").arg(world);
    let limits = call.limits();
    Ok(Planning {
        planner,
        places,
        around,
        heights: call.host.heights(world).ok_or_else(gone)?,
        most: [Limit::BlockEntities, Limit::Entities].map(|limit| limits.get(limit)),
        random: call.context()?.random(),
    })
}

/// What a player is told when the generator gives nothing. The limits are those of the player.
pub fn why(trouble: &Trouble, limits: &Limits) -> Message {
    let most = |text, limit| Message::new(text).arg(grouped(limits.get(limit)));
    match trouble {
        Trouble::Missing => Message::new("common.terrain.missing"),
        Trouble::Denied => Message::new("common.terrain.denied"),
        Trouble::NoGenerator => Message::new("common.terrain.no-generator"),
        // Only a feature or structure can be unknown, and those are told by their id.
        Trouble::Unknown | Trouble::NoStart => Message::new("common.terrain.no-start"),
        Trouble::WorldGone => Message::new("common.terrain.world-gone"),
        Trouble::TooLarge => Message::new("common.terrain.too-large"),
        Trouble::Busy => Message::new("common.terrain.busy"),
        Trouble::NotLoaded => Message::new("common.terrain.not-loaded"),
        Trouble::ManyBlockEntities => {
            most("common.terrain.many-block-entities", Limit::BlockEntities)
        }
        Trouble::ManyEntities => most("common.terrain.many-entities", Limit::Entities),
        Trouble::Failed(reason) => Message::new("common.terrain.failed").arg(reason.clone()),
    }
}
