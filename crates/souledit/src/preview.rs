//! Shows players what the next click with their brush changes, with false blocks only their client
//! knows. Nothing runs while nobody holds such a brush in their session.

use std::collections::HashMap;
use std::mem;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use souledit_commands::preview::{Changes, Next, Picture, Watch, body};
use souledit_commands::session::{Sender, Session, Slot};
use souledit_commands::{NewEdit, Question, Reply, Then};
use souledit_core::common::pos::{BlockBox, BlockPos};
use souledit_core::engine::{Rehearsal, Rehearsed};
use soulkit_server::sdk::abi::worlds::query_limits::MAX_STATES_AT;
use soulkit_server::sdk::prelude::*;
use soulkit_server::sdk::{BlockState, WorldHandle, scheduler, warn};
use soulkit_server::trouble;

use crate::foreign::Added;
use crate::outline::{Lines, Spot};
use crate::server::{Server, Shared, block_pos, session};

/// Ticks until a player who was in no world for a moment is followed again.
const AGAIN_TICKS: u64 = 20;

/// The players who are followed now, with what they see.
#[derive(Debug, Default)]
pub struct Previews(Mutex<HashMap<u128, Arc<Mutex<Screen>>>>);

/// What a client shows in place of the world.
#[derive(Debug, Default)]
struct Screen {
    world: Option<WorldHandle>,
    picture: Picture,
}

/// One player who is followed.
#[derive(Debug)]
struct Following {
    place: Place,
    watch: Watch,
    screen: Arc<Mutex<Screen>>,
    /// The box around a change that is too large to be shown block by block.
    frame: Lines,
    asked: Option<Asked>,
    asking: Option<Asking>,
    /// The edits of the world and the changes of the session when the picture was drawn.
    drawn: (u64, u64),
    /// Ticks until the next look.
    rest: u64,
}

/// A place in [`Previews`], given up when this is dropped: also when the server drops a task because
/// it cannot find the player.
#[derive(Debug)]
struct Place {
    shared: Arc<Shared>,
    player: Player,
    /// Whether the player wants no preview any more.
    is_over: bool,
}

/// A rehearsal nobody has answered yet.
#[derive(Debug)]
struct Asked {
    /// Nobody else has it once the rehearsal is over.
    answer: Arc<Mutex<Option<Rehearsed>>>,
    target: BlockPos,
}

/// What a plugin is asked about the next click with its brush. It is there until the plugin has
/// answered, so that it never gets more than one question of a player.
#[derive(Debug)]
struct Asking {
    /// Nobody else has it once there will be no answer any more.
    reply: Arc<Mutex<Option<Reply>>>,
    /// `None` if nobody wants to know any more.
    then: Option<Rest>,
    target: BlockPos,
}

/// Makes the edit of a click out of the answer.
struct Rest(Then<Option<NewEdit>>);

impl std::fmt::Debug for Rest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Rest")
    }
}

impl Previews {
    fn all(&self) -> MutexGuard<'_, HashMap<u128, Arc<Mutex<Screen>>>> {
        lock(&self.0)
    }

    /// Gives all clients the blocks of the world back.
    pub fn stop(&self, ctx: &Ctx<'_>) {
        let all = mem::take(&mut *self.all());
        for (player, screen) in all {
            let mut screen = lock(&screen);
            let restore = screen.picture.shown().collect();
            let changes = Changes {
                restore,
                ..Changes::default()
            };
            let player = Player::new(Uuid::from_u128(player));
            // Fails only when the player has left.
            let _ = screen.tell(ctx, &player, &changes, None);
            screen.picture.forget();
        }
    }
}

/// Starts to follow a player if a brush of theirs shows something and nobody follows them yet.
pub fn follow(shared: &Arc<Shared>, slot: &Arc<Slot>) -> Result<()> {
    let Sender::Player(id) = slot.sender() else {
        return Ok(());
    };
    if !slot.is_ready() || !slot.with(Session::expects_previews) {
        return Ok(());
    }
    let screen = Arc::default();
    {
        let mut all = shared.previews.all();
        if all.contains_key(&id) {
            return Ok(());
        }
        all.insert(id, Arc::clone(&screen));
    }
    let place = Place {
        shared: Arc::clone(shared),
        player: Player::new(Uuid::from_u128(id)),
        is_over: false,
    };
    go_on(
        Following {
            place,
            watch: Watch::default(),
            screen,
            frame: Lines::default(),
            asked: None,
            asking: None,
            drawn: (0, 0),
            rest: 0,
        },
        0,
    )
}

fn go_on(mut following: Following, ticks: u64) -> Result<()> {
    let Ok(owner) = scheduler::owner_of_entity(following.place.player.uuid()) else {
        return Ok(());
    };
    scheduler::run_on(owner, ticks, move |ctx| match following.step(ctx)? {
        Some(ticks) => go_on(following, ticks),
        None => Ok(()),
    })?;
    Ok(())
}

impl Drop for Place {
    fn drop(&mut self) {
        let id = self.player.uuid().to_u128();
        self.shared.previews.all().remove(&id);
        // Somebody may have switched it on again before we gave up our place, and who is only between
        // two worlds comes back.
        let ticks = if self.is_over { 0 } else { AGAIN_TICKS };
        let shared = Arc::clone(&self.shared);
        // Fails only when the plugin stops.
        let _ = scheduler::run_on(Owner::Background, ticks, move |_| {
            let slot = shared.state.sessions.present(id);
            slot.map_or(Ok(()), |slot| follow(&shared, &slot))
        });
    }
}

impl Following {
    /// Looks if it is time, and shows what is known by now. Gives the ticks until the next step, if
    /// there is one.
    fn step(&mut self, ctx: &Ctx<'_>) -> Result<Option<u64>> {
        let Ok(at) = self.place.player.position() else {
            // The player has left or is between two worlds; our place knows what to do.
            return Ok(None);
        };
        let screen = Arc::clone(&self.screen);
        let mut screen = lock(&screen);
        let number = |world: WorldHandle| (world.index, world.generation);
        if screen.world.map(number) != Some(number(at.world)) {
            // The client has forgotten the blocks of the other world.
            self.call_off(screen.world);
            self.frame.clear();
            screen.picture.forget();
            screen.world = Some(at.world);
        }
        let body = body([at.pos.x, at.pos.y, at.pos.z]);
        let mut wanted = None;
        if self.rest == 0 {
            self.rest = u64::from(self.place.shared.state.settings().brush.preview_ticks);
            if self.asked.is_some() || self.is_asking() {
                // It takes long: what is still shown belongs to another click.
                wanted = Some(Vec::new());
            }
            match self.look(ctx, at.world) {
                Next::Same => {}
                Next::Off => {
                    self.call_off(Some(at.world));
                    self.draw(ctx, &mut screen, Vec::new(), &body)?;
                    self.place.is_over = true;
                    return Ok(None);
                }
                Next::Nothing => {
                    self.call_off(Some(at.world));
                    wanted = Some(Vec::new());
                }
                Next::Target(target) => {
                    self.call_off(Some(at.world));
                    wanted = Some(vec![target]);
                }
                Next::Edit(edit, target) => self.ask(ctx, *edit, target),
                Next::Ask(question, target) => {
                    self.call_off(Some(at.world));
                    if self.asking.is_some() {
                        // It still thinks about a former click. This one has its turn then.
                        self.watch.forget();
                        wanted = Some(vec![target]);
                    } else {
                        self.ask_plugin(*question, target);
                    }
                }
            }
        }
        if let Some((reply, then, target)) = self.replied() {
            let shared = &self.place.shared;
            let server = Server::new(Arc::clone(shared), self.sender(), ctx);
            match then.0(&server, reply) {
                Some(edit) => self.ask(ctx, edit, target),
                None => wanted = Some(vec![target]),
            }
        }
        if let Some((answer, asked)) = self.answered() {
            wanted = match answer {
                Some(Rehearsed::Blocks(blocks)) => Some(blocks),
                Some(Rehearsed::Failed) => Some(vec![asked.target]),
                Some(Rehearsed::TooMany(area)) => {
                    self.draw(ctx, &mut screen, Vec::new(), &body)?;
                    let (spot, settings) = (Spot::of(&at), self.place.shared.state.settings());
                    let marks = spot.frame(area);
                    let player = &self.place.player;
                    self.frame.draw(marks, player, spot, &settings.outline);
                    None
                }
                None => {
                    // Something else has called it off.
                    self.watch.forget();
                    wanted
                }
            };
        }
        if let Some(wanted) = wanted {
            self.draw(ctx, &mut screen, wanted, &body)?;
        } else {
            let changes = screen.picture.stand(&body);
            self.tell(ctx, &screen, &changes)?;
        }
        let is_waiting = self.asked.is_some() || self.is_asking();
        let ticks = if is_waiting { 1 } else { self.rest };
        self.rest -= ticks;
        Ok(Some(ticks))
    }

    fn look(&mut self, ctx: &Ctx<'_>, world: WorldHandle) -> Next {
        let shared = &self.place.shared;
        let server = Server::new(Arc::clone(shared), self.sender(), ctx);
        let edits = self.edits(world);
        self.watch
            .look(self.sender(), &shared.state, edits, &server)
    }

    fn sender(&self) -> Sender {
        Sender::Player(self.place.player.uuid().to_u128())
    }

    /// How many edits of a world are over.
    fn edits(&self, world: WorldHandle) -> u64 {
        let running = self.place.shared.running.get();
        running.map_or(0, |running| running.edits.over_in(world))
    }

    /// Wants to know what an edit would change, and nothing else any more.
    fn ask(&mut self, ctx: &Ctx<'_>, edit: NewEdit, target: BlockPos) {
        self.forget_question();
        let answer = Arc::new(Mutex::new(None));
        self.asked = Some(Asked {
            answer: Arc::clone(&answer),
            target,
        });
        let shared = &self.place.shared;
        let most = shared.state.settings().brush.preview_blocks as usize;
        let rehearsal = Rehearsal::new(most, move |found| *lock(&answer) = Some(found));
        Server::new(Arc::clone(shared), self.sender(), ctx).rehearse(edit, rehearsal);
    }

    /// Wants to know from a plugin what a click does.
    fn ask_plugin(&mut self, question: Question<Option<NewEdit>>, target: BlockPos) {
        let Question { used, then } = question;
        let reply = Arc::new(Mutex::new(None));
        self.asking = Some(Asking {
            reply: Arc::clone(&reply),
            then: Some(Rest(then)),
            target,
        });
        Added::use_brush(&self.place.shared, used, move |said| {
            *lock(&reply) = Some(said);
        });
    }

    /// Nobody waits for the plugin any more, which may still be at it.
    fn forget_question(&mut self) {
        if let Some(asking) = &mut self.asking {
            asking.then = None;
        }
    }

    /// Whether somebody waits for a plugin.
    fn is_asking(&self) -> bool {
        let asking = self.asking.as_ref();
        asking.is_some_and(|asking| asking.then.is_some())
    }

    /// What a plugin has answered, if it has and somebody wants to know.
    fn replied(&mut self) -> Option<(Reply, Rest, BlockPos)> {
        let asking = self.asking.as_ref()?;
        // In this order, or an answer that comes in between would be missed.
        let is_over = Arc::strong_count(&asking.reply) == 1;
        let reply = lock(&asking.reply).take();
        if !is_over && reply.is_none() {
            return None;
        }
        let Asking { then, target, .. } = self.asking.take()?;
        Some((reply.unwrap_or(Ok(None)), then?, target))
    }

    /// Wants to know nothing any more.
    fn call_off(&mut self, world: Option<WorldHandle>) {
        self.forget_question();
        if self.asked.take().is_some()
            && let Some((world, running)) = world.zip(self.place.shared.running.get())
        {
            let session = session(self.sender());
            running.edits.stop_rehearsing(session, world);
        }
    }

    /// The rehearsal if it is over, with what it has found unless it was called off.
    fn answered(&mut self) -> Option<(Option<Rehearsed>, Asked)> {
        let asked = self.asked.as_ref()?;
        // In this order, or an answer that comes in between would be missed.
        let is_over = Arc::strong_count(&asked.answer) == 1;
        let answer = lock(&asked.answer).take();
        if !is_over && answer.is_none() {
            return None;
        }
        self.asked.take().map(|asked| (answer, asked))
    }

    /// Shows these blocks and nothing else.
    fn draw(
        &mut self,
        ctx: &Ctx<'_>,
        screen: &mut Screen,
        wanted: Vec<BlockPos>,
        body: &BlockBox,
    ) -> Result<()> {
        self.frame.clear();
        let slot = self.place.shared.state.sessions.get(self.sender());
        let world = screen.world.map_or(0, |world| self.edits(world));
        // After a click the client has blocks of the world again.
        let now = (world, slot.version());
        let anew = mem::replace(&mut self.drawn, now) != now;
        let changes = screen.picture.draw(wanted, body, anew);
        self.tell(ctx, screen, &changes)
    }

    fn tell(&self, ctx: &Ctx<'_>, screen: &Screen, changes: &Changes) -> Result<()> {
        let settings = self.place.shared.state.settings();
        let block = Some(settings.brush.preview_block.as_str());
        screen.tell(ctx, &self.place.player, changes, block)
    }
}

impl Screen {
    /// Sends a client what has changed, with `block` as the false one.
    fn tell(
        &self,
        ctx: &Ctx<'_>,
        player: &Player,
        changes: &Changes,
        block: Option<&str>,
    ) -> Result<()> {
        let Some(world) = self.world.filter(|_| *changes != Changes::default()) else {
            return Ok(());
        };
        let world = ctx.world(world);
        let mut blocks = Vec::with_capacity(changes.show.len() + changes.restore.len());
        let restore: Vec<_> = changes.restore.iter().copied().map(block_pos).collect();
        for restore in restore.chunks(MAX_STATES_AT as usize) {
            let states = world.blocks_at(restore)?;
            let there = restore.iter().copied().zip(states);
            // The client has no chunk either where the server has none.
            blocks.extend(there.filter(|&(_, state)| state != BlockState::NONE));
        }
        if let Some(block) = block.filter(|_| !changes.show.is_empty()) {
            match BlockState::parse(block) {
                Ok(state) => {
                    blocks.extend(changes.show.iter().map(|&at| (block_pos(at), state)));
                }
                Err(error) => {
                    trouble::note("showing a preview", &error);
                    warn!("The block of a preview, {block}, is unknown: {error}");
                }
            }
        }
        player.view().blocks(&blocks)
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
