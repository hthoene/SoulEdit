//! Worlds that SoulWorlds gives other ground: what was noted of the ground before must not be written
//! into it. Of a deleted world only the number is noted under which SoulWorlds keeps it, since its
//! history goes by its identity.
//!
//! Without SoulWorlds nothing of this happens, and it costs nothing.

use soulkit_api::{Event, record};
use soulkit_server::sdk::{Concurrent, Load, Result, Uuid};
use soulkit_server::worlds;

use crate::plugin::SoulEdit;

record! {
    /// A world as SoulWorlds names it.
    pub struct Named {
        /// The UUID in its folder.
        identity: Option<Uuid>,
    }
}

record! {
    /// What has become of a world. SoulWorlds' docs/api.md describes it.
    pub struct Renewed {
        /// What.
        change: String,
        /// Its id.
        world: String,
        /// The UUID in its folder.
        identity: Option<Uuid>,
        /// The one that had to go for it.
        left: Option<Named>,
        /// The number under which the world that has gone is kept.
        kept: Option<u64>,
        /// The number the world had that is there now.
        back: Option<u64>,
    }
}

/// Hears it from SoulWorlds. In `load`.
pub fn listen(load: &mut Load<SoulEdit, Concurrent>) -> Result<()> {
    let told: Event<Renewed> = Event::new("soulworlds:world-fields", "");
    told.listen(load, |plugin, _, now| {
        let Some(identity) = now.identity.map(Uuid::to_u128) else {
            return Ok(());
        };
        let left = now.left.as_ref().and_then(|left| left.identity);
        let worlds = &plugin.shared.state.worlds;
        let is_open = |id: &str| worlds::find(id).is_some();
        match &*now.change {
            "deleted" => worlds.put_away(&now.world, identity, now.kept),
            "regenerated" => worlds.renewed(&now.world, identity, now.kept, None),
            "exchanged" if left.map(Uuid::to_u128) == Some(identity) => {
                worlds.renewed(&now.world, identity, now.kept, now.back);
            }
            "restored" | "exchanged" => {
                if let Some(left) = left {
                    worlds.put_away(&now.world, left.to_u128(), now.kept);
                }
                worlds.restored(&now.world, identity, now.back, is_open);
            }
            _ => return Ok(()),
        }
        plugin.save_worlds_soon();
        Ok(())
    })?;
    Ok(())
}
