//! What players and the console type and click: runs it and carries out the answer.

use std::sync::Arc;

use souledit_commands::edit::hurry;
use souledit_commands::session::{Sender, Session};
use souledit_commands::{
    COMMANDS, Click, Command, CommandsAt, Group, Hand, Handler, Outcome, Question, Taker, click,
    is_off_hand_brush, list_group, run, scroll, taker,
};
use souledit_core::common::pos::BlockPos;
use souledit_core::common::state::Direction;
use soulkit::command::run::suggest;
use soulkit::command::spec::Root;
use soulkit::command::suggest::{Suggestions, suggest_in};
use soulkit::message::{Message, Tone};
use soulkit::selection::Area;
use soulkit_server::register::{Runs, Source};
use soulkit_server::sdk::abi::{events::interact, face, hand};
use soulkit_server::sdk::prelude::*;
use soulkit_server::sdk::{Concurrent, event, scheduler, server};

use crate::foreign::Added;
use crate::plugin::SoulEdit;
use crate::server::{Anywhere, Place, Server, Shared};
use crate::{chunks, exchange, outline, players, preview};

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
        let server = Server::answering(Arc::clone(shared), &source, ctx);
        server.log(command, line);
        let outcome = run(command, line, sender, &shared.state, &server);
        carry_out(&server, outcome)?;
        let slot = shared.state.sessions.get(sender);
        outline::follow(shared, &slot)?;
        exchange::changed(shared, &slot, None)?;
        preview::follow(shared, &slot)?;
        players::expect_clicks(shared, &slot)?;
        players::save_later(shared, &slot);
        Ok(())
    }

    fn list(&self, group: &'static Group, source: Source, ctx: &Ctx<'_>) -> Result<()> {
        let server = Server::answering(Arc::clone(&self.0), &source, ctx);
        server.send(list_group(group, &server));
        Ok(())
    }

    fn suggest(&self, command: &'static Command, line: &str, source: Source) -> Suggestions {
        let server = Server::new(Arc::clone(&self.0), source.sender, Anywhere);
        suggest(command, line, &server)
    }

    fn suggest_in(&self, group: &'static Group, line: &str, source: Source) -> Suggestions {
        let server = Server::new(Arc::clone(&self.0), source.sender, Anywhere);
        suggest_in(COMMANDS, group, line, &server)
    }
}

/// Follows clicks.
pub fn register(load: &mut Load<SoulEdit, Concurrent>) -> Result<()> {
    load.on::<event::PlayerInteract>().handle(interact)?;
    load.on::<event::PlayerItemHeld>().handle(turn_wheel)?;
    Ok(())
}

/// The slots of the hotbar.
const SLOTS: u32 = 9;

/// Another slot, one beside the last: perhaps the mouse wheel, which can be the setting of a brush.
fn turn_wheel(
    plugin: &SoulEdit,
    ctx: &Ctx<'_>,
    event: &mut event::ItemHeldEvent<'_>,
) -> Result<()> {
    let state = &plugin.shared.state;
    let sender = Sender::Player(event.player().to_u128());
    let slot = state.sessions.get(sender);
    if !slot.with(Session::expects_scrolling) {
        // Nearly all end here.
        return Ok(());
    }
    let forward = match (event.slot() + SLOTS - event.previous()) % SLOTS {
        1 => true,
        8 => false,
        _ => return Ok(()),
    };
    let held = ctx.player(event.player());
    // An empty hand has a kind too, but one without a name.
    let name = |slot: &str| {
        let item = held.slot(slot)?;
        (!item.is_empty()).then(|| item.kind()?.name()).transpose()
    };
    let main = name(&format!("hotbar.{}", event.previous()))?;
    let off = name(Hand::Off.slot())?;
    let server = Server::new(Arc::clone(&plugin.shared), sender, ctx);
    let turned = scroll(
        (main.as_deref(), off.as_deref()),
        forward,
        sender,
        state,
        &server,
    );
    if let Some(outcome) = turned {
        event.cancel();
        carry_out(&server, outcome)?;
        preview::follow(&plugin.shared, &slot)?;
        players::save_later(&plugin.shared, &slot);
    }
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
        let held = ctx.player(event.player()).slot(Hand::Main.slot())?;
        (!held.is_empty()).then(|| held.kind())
    } else {
        let held = event.item();
        (!held.is_empty()).then(|| held.kind())
    };
    let held = held.transpose()?;
    let state = &plugin.shared.state;
    let sender = Sender::Player(event.player().to_u128());
    let slot = state.sessions.get(sender);
    if !slot.with(Session::expects_clicks) {
        // Most clicks end here.
        let wand = &state.settings().wand;
        let is = |item: &str| Ok::<_, Error>(held == Some(Key::of(item)?));
        if !is(&wand.item)? && !is(&wand.navigation_item)? {
            return Ok(());
        }
    }
    let on = is_on_block.then(|| {
        let at = event.pos();
        (BlockPos::new(at.x, at.y, at.z), side(event.face()))
    });
    let made = Click { is_left, on };
    let main = held.map(Key::name).transpose()?;
    let server = Server::new(Arc::clone(&plugin.shared), sender, ctx);
    let taker = main
        .as_deref()
        .and_then(|item| taker(item, made, sender, state, &server));
    let (taker, item) = match (taker, main) {
        // The main hand has done something already.
        (Some(_), _) if is_other_hand => {
            event.cancel();
            return Ok(());
        }
        (Some(taker), Some(item)) => (taker, item),
        (None, main) if is_other_hand => {
            let item = event.item();
            if item.is_empty() {
                return Ok(());
            }
            let item = item.kind()?.name()?;
            if !is_off_hand_brush(main.as_deref(), &item, sender, state, &server) {
                return Ok(());
            }
            (Taker::Bound, item)
        }
        _ => return Ok(()),
    };
    event.cancel();
    // A click on a block may be followed by one in the air for the same click. To set a point
    // twice does no harm.
    let is_wand = matches!(taker, Taker::Wand(..));
    if !is_wand && !slot.is_new_click(server::stats()?.tick) {
        return Ok(());
    }
    carry_out(&server, click(taker, &item, made, sender, state, &server))?;
    exchange::changed(&plugin.shared, &slot, None)?;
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

/// Runs commands as the player, as soon as their world has time for it: a click may not change
/// anything itself.
fn run_soon(server: &Server<impl Place>, all: Vec<CommandsAt>) -> Result<()> {
    let Sender::Player(player) = server.sender else {
        return Ok(());
    };
    let shared = Arc::clone(&server.shared);
    let player = Uuid::from_u128(player);
    let owner = scheduler::owner_of_entity(player)?;
    scheduler::run_on(owner, 0, move |ctx| run_all(&shared, player, ctx, all))?;
    Ok(())
}

/// Runs commands as the player, each at its place. Our own go the short way: a WASM guest cannot be
/// called while it calls the server.
fn run_all(shared: &Arc<Shared>, player: Uuid, ctx: &Ctx<'_>, all: Vec<CommandsAt>) -> Result<()> {
    let sender = Sender::Player(player.to_u128());
    let slot = shared.state.sessions.get(sender);
    let roots = shared.state.roots();
    let world = Player::new(player).position()?.world;
    for CommandsAt {
        world: id,
        area,
        lines,
    } in all
    {
        slot.change(|session| {
            let area = Area::Cuboid([area.min(), area.max()]);
            souledit_commands::exchange::select(&mut session.selections, &id, area);
        });
        for line in lines {
            let (first, rest) = line.split_once(' ').unwrap_or((&line, ""));
            // Each has random choices of its own and sees the selection as it is then.
            let server = Server::new(Arc::clone(shared), sender, ctx);
            let Some(root) = roots.get(first) else {
                let as_player = soulkit_server::sdk::Sender::Player(player);
                if let Err(error) = ctx.world(world).run_command(as_player, &line) {
                    let what = Message::new("brush.command.refused").arg(error.to_string());
                    server.send(vec![what.tone(Tone::Error)]);
                    return Ok(());
                }
                continue;
            };
            let named = root.command(rest);
            let named = named.or_else(|| root.command(&format!("{rest} ")));
            match (root, named) {
                (_, Some((command, start))) => {
                    let line = rest.get(start..).unwrap_or_default();
                    let state = &shared.state;
                    server.log(command, line);
                    let mut outcome = run(command, line, sender, state, &server);
                    if let Outcome::Edit(edit) = &mut outcome {
                        hurry(edit);
                    }
                    carry_out(&server, outcome)?;
                }
                (Root::Group(group, _), None) => server.send(list_group(group, &server)),
                (Root::Command(_), None) => {}
            }
        }
    }
    outline::follow(shared, &slot)?;
    exchange::changed(shared, &slot, None)?;
    preview::follow(shared, &slot)?;
    players::expect_clicks(shared, &slot)?;
    players::save_later(shared, &slot);
    Ok(())
}

/// Asks a plugin what a click with its brush does, and does it on a later tick of the player.
fn ask_brush(server: &Server<impl Place>, question: Question<Outcome>) {
    let Sender::Player(player) = server.sender else {
        return;
    };
    let (shared, sender) = (Arc::clone(&server.shared), server.sender);
    let Question { used, then } = question;
    Added::use_brush(&server.shared, used, move |reply| {
        let owner = scheduler::owner_of_entity(Uuid::from_u128(player));
        let went_on = owner.and_then(|owner| {
            scheduler::run_on(owner, 0, move |ctx| {
                let server = Server::new(shared, sender, ctx);
                let outcome = then(&server, reply);
                carry_out(&server, outcome)
            })
        });
        // Fails only when the player has left.
        drop(went_on);
    });
}

pub fn carry_out(server: &Server<impl Place>, outcome: Outcome) -> Result<()> {
    match outcome {
        Outcome::Reply(lines) => server.send(lines),
        Outcome::Hint(line) => server.tell_click(line),
        Outcome::Edit(edit) => server.start(edit),
        Outcome::Replay(replay) => server.replay(replay),
        Outcome::DeleteChunks(order) => chunks::delete(server, order),
        Outcome::RestoreChunks(order) => chunks::restore(server, order),
        Outcome::ClearHistory(whose) => server.clear_history(whose),
        Outcome::Give { item, done, full } => {
            let given = server.give(&item)?;
            server.send(vec![if given { done } else { full }]);
        }
        Outcome::Work { task, after_edits } => server.work(task, after_edits),
        Outcome::Move(there) => server.go(there)?,
        Outcome::Commands(all) => run_soon(server, all)?,
        Outcome::Ask(question) => ask_brush(server, question),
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
