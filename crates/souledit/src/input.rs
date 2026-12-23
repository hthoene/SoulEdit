//! What players and the console type and click: runs it and carries out the answer.

use std::sync::Arc;

use souledit_commands::session::{Sender, Session};
use souledit_commands::{
    COMMANDS, Click, Command, Group, Handler, Outcome, Taker, click, run, taker,
};
use souledit_core::common::pos::BlockPos;
use souledit_core::common::state::Direction;
use soulkit::command::run::suggest;
use soulkit::command::{help, suggest::Suggestions};
use soulkit_server::register::{Runs, Source};
use soulkit_server::sdk::abi::{events::interact, face, hand};
use soulkit_server::sdk::prelude::*;
use soulkit_server::sdk::{Concurrent, event, info, scheduler, server};

use crate::plugin::SoulEdit;
use crate::server::{Anywhere, Place, Server, Shared};
use crate::{outline, players};

/// Runs our commands.
#[derive(Debug)]
pub struct Commands(pub Arc<Shared>);

impl Runs<souledit_commands::SoulEdit, Handler> for Commands {
    fn run(
        &self,
        command: &'static Command,
        line: &str,
        source: Source,
        ctx: &Ctx<'_>,
    ) -> Result<()> {
        let (shared, sender) = (&self.0, source.sender);
        let server = Server::new(Arc::clone(shared), sender, ctx);
        if shared.state.settings().log.commands {
            info!("{}: {} {line}", server.sender_name(), command.typed());
        }
        let outcome = run(command, line, sender, &shared.state, &server);
        carry_out(&server, outcome)?;
        let slot = shared.state.sessions.get(sender);
        outline::follow(shared, &slot)?;
        players::expect_clicks(shared, &slot)?;
        players::save_later(shared, &slot);
        Ok(())
    }

    fn list(&self, group: &'static Group, source: Source, ctx: &Ctx<'_>) -> Result<()> {
        let server = Server::new(Arc::clone(&self.0), source.sender, ctx);
        server.send(help::group(group, COMMANDS, &server));
        Ok(())
    }

    fn suggest(&self, command: &'static Command, line: &str, source: Source) -> Suggestions {
        let server = Server::new(Arc::clone(&self.0), source.sender, Anywhere);
        suggest(command, line, &server)
    }
}

/// Follows clicks.
pub fn register(load: &mut Load<SoulEdit, Concurrent>) -> Result<()> {
    load.on::<event::PlayerInteract>().handle(interact)?;
    Ok(())
}

/// A click with a brush, a tool or a wand does what these do and nothing else.
fn interact(plugin: &SoulEdit, ctx: &Ctx<'_>, event: &mut event::InteractEvent<'_>) -> Result<()> {
    let action = event.action();
    let (is_left, is_on_block) = match action {
        interact::LEFT_CLICK_BLOCK => (true, true),
        interact::LEFT_CLICK_AIR => (true, false),
        interact::USE_ON_BLOCK => (false, true),
        interact::USE_ITEM => (false, false),
        _ => return Ok(()),
    };
    // The client may use the other hand after the main one; that is the same click.
    let is_other_hand = event.hand() != hand::MAIN;
    // An empty hand has a kind too, but one without a name.
    let held = if is_other_hand {
        let held = ctx.player(event.player()).slot("weapon.mainhand")?;
        (!held.is_empty()).then(|| held.kind())
    } else {
        let held = event.item();
        (!held.is_empty()).then(|| held.kind())
    };
    let Some(held) = held.transpose()? else {
        return Ok(());
    };
    let state = &plugin.shared.state;
    let sender = Sender::Player(event.player().to_u128());
    let slot = state.sessions.get(sender);
    if !slot.with(Session::expects_clicks) {
        // Most clicks end here.
        let wand = &state.settings().wand;
        let is_wand = held == Key::of(&wand.item)? || held == Key::of(&wand.navigation_item)?;
        if !is_wand {
            return Ok(());
        }
    }
    let on = is_on_block.then(|| {
        let at = event.pos();
        (BlockPos::new(at.x, at.y, at.z), side(event.face()))
    });
    let made = Click { is_left, on };
    let item = held.name()?;
    let server = Server::new(Arc::clone(&plugin.shared), sender, ctx);
    let Some(taker) = taker(&item, made, sender, state, &server) else {
        return Ok(());
    };
    event.cancel();
    if is_other_hand {
        return Ok(());
    }
    // A click on a block may be followed by one in the air for the same click. To set a point
    // twice does no harm.
    let is_wand = matches!(taker, Taker::Wand(..));
    if !is_wand && !slot.is_new_click(server::stats()?.tick) {
        return Ok(());
    }
    carry_out(&server, click(taker, &item, made, sender, state, &server))?;
    players::save_later(&plugin.shared, &slot);
    Ok(())
}

fn side(number: u32) -> Direction {
    match number {
        face::DOWN => Direction::Down,
        face::NORTH => Direction::North,
        face::SOUTH => Direction::South,
        face::WEST => Direction::West,
        face::EAST => Direction::East,
        _ => Direction::Up,
    }
}

fn carry_out(server: &Server<impl Place>, outcome: Outcome) -> Result<()> {
    match outcome {
        Outcome::Reply(lines) => server.send(lines),
        Outcome::Hint(line) => server.tell_click(line),
        Outcome::Edit(edit) => server.start(edit),
        Outcome::Replay(replay) => server.replay(replay),
        Outcome::ClearHistory(whose) => server.clear_history(whose),
        Outcome::Give { item, done, full } => {
            let given = server.give(&item)?;
            server.send(vec![if given { done } else { full }]);
        }
        Outcome::Work { task, after_edits } => server.work(task, after_edits),
        Outcome::Move(there) => server.go(there)?,
        Outcome::Later(job) => {
            let server = server.anywhere();
            scheduler::run_async(move || {
                let lines = job(&server);
                server.send(lines);
            })?;
        }
    }
    Ok(())
}
