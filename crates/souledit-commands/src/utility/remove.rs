//! `/remove`: removes entities that are no mobs.

use souledit_core::common::nbt::{Compound, Tag};
use souledit_core::op::EntityFilter;
use soulkit::arguments;
use soulkit::command::Required;
use soulkit::command::kind::Choice;

use super::removing::{self, RADIUS};
use crate::{Command, SoulEdit};

/// Entities that go together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Things {
    All,
    Items,
    Orbs,
    Projectiles,
    Boats,
    Minecarts,
    Tnt,
    FallingBlocks,
    Paintings,
    ItemFrames,
    ArmorStands,
    EndCrystals,
    Displays,
}

const THINGS: Choice<Things> = Choice(&[
    (&["items", "item", "drops"], Things::Items),
    (&["xp", "orbs"], Things::Orbs),
    (&["arrows", "arrow", "projectiles"], Things::Projectiles),
    (&["boats", "boat"], Things::Boats),
    (&["minecarts", "minecart"], Things::Minecarts),
    (&["tnt"], Things::Tnt),
    (&["fallingblocks", "fallingblock"], Things::FallingBlocks),
    (&["paintings", "painting"], Things::Paintings),
    (&["itemframes", "itemframe"], Things::ItemFrames),
    (&["armorstands", "armorstand"], Things::ArmorStands),
    (&["endcrystals", "endcrystal"], Things::EndCrystals),
    (&["displays", "display"], Things::Displays),
    (&["all"], Things::All),
]);

arguments! {
    struct Input for SoulEdit {
        things: Things = Required(THINGS),
        radius: f64 = Required(RADIUS),
    }
}

pub const COMMAND: Command = Command::with(&["remove", "rem", "rement"], "souledit.utility.remove", |given, call| {
        let input = Input::read(given)?;
        removing::remove(call, (input.radius, None), input.things, "utility.remove.done")
    })
.text("utility.remove")
.takes(Input::PARAMS);

/// What a type of entity belongs to; `None` for mobs and all that is not to be removed.
fn things(id: &str) -> Option<Things> {
    Some(match id.strip_prefix("minecraft:")? {
        "item" => Things::Items,
        "experience_orb" => Things::Orbs,
        "arrow" | "breeze_wind_charge" | "dragon_fireball" | "egg" | "ender_pearl"
        | "experience_bottle" | "eye_of_ender" | "fireball" | "firework_rocket"
        | "fishing_bobber" | "lingering_potion" | "llama_spit" | "shulker_bullet"
        | "small_fireball" | "snowball" | "spectral_arrow" | "splash_potion" | "trident"
        | "wind_charge" | "wither_skull" => Things::Projectiles,
        "tnt" => Things::Tnt,
        "falling_block" => Things::FallingBlocks,
        "painting" => Things::Paintings,
        "item_frame" | "glow_item_frame" => Things::ItemFrames,
        "armor_stand" => Things::ArmorStands,
        "end_crystal" => Things::EndCrystals,
        "block_display" | "item_display" | "text_display" => Things::Displays,
        // One for each kind of wood and of content.
        id if id.ends_with("_boat") || id.ends_with("_raft") => Things::Boats,
        id if id == "minecart" || id.ends_with("_minecart") => Things::Minecarts,
        _ => return None,
    })
}

impl EntityFilter for Things {
    fn takes(&self, data: &Compound) -> bool {
        let Some(Tag::String(id)) = data.get("id") else {
            return false;
        };
        things(id).is_some_and(|things| *self == Self::All || *self == things)
    }
}
