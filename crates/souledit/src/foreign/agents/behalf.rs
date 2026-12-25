//! For whom an agent builds, and what that lets it do: what the player may do themself, and nothing
//! that only a right of operators lets them do.

use std::collections::BTreeSet;
use std::sync::Arc;

use souledit_api::sdk::Uuid;
use souledit_commands::Host as _;
use souledit_commands::session::Sender;
use soulkit_api::tools::Instead;
use soulkit_api::{Fault, Function, Reason, Refused, record};
use soulkit_server::sdk::{OfflinePlayer, Player};

use super::owners::SOULGUARD;
use super::records::{Form, Part, Step};
use crate::server::{Anywhere, Server, Shared};

/// What lets players pass the refusals of plots, and what operators have who edit anywhere.
const PASSING: [&str; 6] = [
    "souledit.bypass.regions",
    "soulplots.admin",
    "soulplots.admin.build.road",
    "soulplots.admin.build.unowned",
    "soulplots.admin.build.other",
    "soulplots.worldedit.bypass",
];

const BYPASS: Function<Passing, Bypass> = Function::restricted("player.bypass", "");

record! {
    /// Whom `SoulGuard` is asked about.
    struct Passing {
        /// The player.
        player: Uuid,
        /// The id of the world.
        world: String,
    }
}

record! {
    /// Whether they pass regions.
    struct Bypass {
        /// Whether they do.
        bypass: bool,
    }
}

/// Whether a player may change what is protected because of a right that has nothing to do with the
/// place. An agent does not have it, so what is protected counts as if they were a stranger there,
/// apart from places of their own. Waits for other plugins: not on a tick.
pub fn passes(player: Uuid, world: &str) -> bool {
    let is_op = OfflinePlayer::of(player).is_op();
    let who = Player::new(player);
    let has = |node: &&str| who.has_permission(node).unwrap_or(true);
    if is_op.unwrap_or(false) || PASSING.iter().any(has) {
        return true;
    }
    let asked = Passing {
        player,
        world: world.to_owned(),
    };
    match SOULGUARD.call_from_thread(&BYPASS, asked) {
        Ok(answer) => answer.bypass,
        // It is not there.
        Err(Fault::Missing(_)) => false,
        // Rather too careful.
        Err(_) => true,
    }
}

/// Refuses what the player may not do with the commands of `SoulEdit`.
pub fn check(
    shared: &Arc<Shared>,
    player: Uuid,
    needed: impl IntoIterator<Item = &'static str>,
) -> Result<(), Instead> {
    let id = player.to_u128();
    if shared.state.sessions.present(id).is_none() {
        let text = "the player for whom this is asked is not in the game";
        return Err(Refused::new(Reason::Offline, text).into());
    }
    let server = Server::new(Arc::clone(shared), Sender::Player(id), Anywhere);
    let needed: BTreeSet<_> = needed.into_iter().collect();
    let missing = needed.into_iter();
    let missing: Vec<_> = missing
        .filter(|node| !server.has(Sender::Player(id), node))
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    let text = format!(
        "the player may not do this themself: they lack {}",
        missing.join(", ")
    );
    Err(Refused::new("no-permission".into(), text).into())
}

/// The permissions of the commands that do the same as a step.
pub fn needed(step: &Step) -> impl Iterator<Item = &'static str> + use<> {
    let shape = step.shape.as_ref().map(|form| match (form, &step.part) {
        (Form::Sphere, _) => "souledit.generation.sphere",
        (Form::Cylinder, _) => "souledit.generation.cylinder",
        (Form::Cone, _) => "souledit.generation.cone",
        (Form::Pyramid, _) => "souledit.generation.pyramid",
        (_, Part::Walls) => "souledit.region.walls",
        (_, Part::Shell) => "souledit.region.faces",
        _ => "souledit.region.set",
    });
    let shape = shape.filter(|_| step.pattern.is_some());
    let has_blocks = shape.is_some() || step.layers.is_some();
    [
        shape,
        step.layers.is_some().then_some("souledit.region.set"),
        (has_blocks && step.replace.is_some()).then_some("souledit.region.replace"),
        step.clipboard
            .is_some()
            .then_some("souledit.clipboard.paste"),
        step.biome.is_some().then_some("souledit.biome.set"),
    ]
    .into_iter()
    .flatten()
}
