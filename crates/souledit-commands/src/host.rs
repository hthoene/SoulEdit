//! What commands ask of the server and what they answer.

use std::ops::RangeInclusive;
use std::sync::Arc;

use souledit_core::common::context::{BlockContent, NoBlock};
use souledit_core::common::pos::{BlockBox, BlockPos, ChunkPos};
use souledit_core::common::shape::Shape;
use souledit_core::common::state::StateId;
use souledit_core::engine::{Summary, Updates, Urgency};
use souledit_core::history::{Direction, KeepLimits};
use souledit_core::mask::Mask;
use souledit_core::op::{EntityOperation, Operation, Terrain, TreePlanner};
use souledit_core::trace::Sight;
use souledit_core::upgrade::Upgrade;
use soulkit::command::{self, Caller, Fault, Sender};
use soulkit::message::Message;
use soulkit::report::{AboutServer, Troubles};
use soulkit::selection::Selection;

use crate::brush::Question;
use crate::edit::finished;
use crate::global_mask::KeptOut;
use crate::mobs::MobKinds;
use crate::web::Web;
use crate::{Command, SoulEdit};

/// The server as the sender of a command sees it. No answer may wait for a file or a world.
pub trait Host: Caller<SoulEdit> {
    /// Whether somebody else has a permission.
    fn has(&self, whose: Sender, node: &str) -> bool;

    /// Whether a player is in the game, also if their session cannot be used yet.
    fn is_online(&self, player: u128) -> bool;

    /// What the random choices of the sender's edits are made of here.
    fn seed(&self) -> u64;

    /// Has them made of something else. Only before a command or click asks for anything.
    fn set_seed(&self, seed: u64);

    /// Milliseconds on a clock that never goes back.
    fn now_ms(&self) -> u64;

    /// How long a tick takes on average, in milliseconds.
    fn tick_ms(&self) -> Option<f64>;

    /// What the edits of all senders do now and what that costs. Not for a tick.
    fn activity(&self) -> Activity;

    /// The running edit of a sender. From any thread, also in a tick; without the name.
    fn edit_of(&self, whose: Sender) -> Option<RunningEdit>;

    /// The ids in a registry of the game.
    fn ids(&self, registry: Registry) -> Vec<String>;

    /// The ids of any registry, by its whole name, or with `tags` those of its tags; `None` if the
    /// server has none of this name. Not for a tick.
    fn registry(&self, name: &str, tags: bool) -> Option<Vec<String>>;

    /// The server and its plugins, for a report.
    fn about_server(&self) -> AboutServer;

    /// What went wrong last.
    fn troubles(&self) -> Troubles;

    /// The first block a player looks at within `range` blocks; blocks without collision such as
    /// grass count.
    fn target(&self, range: u32) -> Option<BlockPos>;

    /// Where the player's view ends within `range` blocks, at the latest at the first block that
    /// matches. `None` if it leaves the loaded chunks before that.
    fn sight(&self, range: u32, mask: &dyn Mask) -> Option<Sight>;

    /// The state of a block in the player's world; `None` outside of it and in a chunk that is not
    /// loaded.
    fn state(&self, at: BlockPos) -> Option<StateId>;

    /// What else there is to know about a block in the player's world, loaded as for
    /// [`state`](Self::state). `with_data`: also what its block entity holds.
    fn look(&self, at: BlockPos, with_data: bool) -> Option<Look>;

    /// The id of the item in a hand of the player; `None` if it is empty.
    fn held(&self, hand: Hand) -> Option<String>;

    /// The block that the item in a slot of the player places, in the state the item says. The slot
    /// is named as `/item` names it, `hotbar.0`.
    fn item_block(&self, slot: &str) -> Result<BlockContent, NoBlock>;

    /// A block of any world with its data; `None` where it cannot be read now.
    fn block_in(&self, world: &str, at: BlockPos) -> Option<BlockContent>;

    /// The region at the player that a protection plugin names as the one they may edit.
    fn allowed_region(&self) -> Option<Selection>;

    /// Whether the player may fly.
    fn may_fly(&self) -> bool;

    /// Whether the player holds the sneak key.
    fn is_sneaking(&self) -> bool;

    /// Who knows how trees grow on this server; `None` while it starts.
    fn trees(&self) -> Option<Arc<dyn TreePlanner>>;

    /// The generator of a loaded world.
    fn terrain(&self, world: &str) -> Option<Arc<dyn Terrain>>;

    /// Who knows which entities are what kind of mob; `None` while the server starts.
    fn mob_kinds(&self) -> Option<Arc<dyn MobKinds>>;

    /// Who knows the names of players, also of those who are not in the game.
    fn names(&self) -> Arc<dyn PlayerNames>;

    /// Who upgrades content of older versions of the game.
    fn upgrade(&self) -> Option<Arc<dyn Upgrade>>;

    /// Who talks to servers in the web; `None` if this build cannot.
    fn web(&self) -> Option<Arc<dyn Web>>;

    /// The lowest and the highest block of a loaded world.
    fn heights(&self, world: &str) -> Option<RangeInclusive<i32>>;

    /// What there is to tell about a loaded chunk of the world the sender is in; `None` if it is
    /// not loaded.
    fn chunk(&self, at: ChunkPos) -> Option<ChunkFacts>;

    /// Whether the server can delete chosen chunks; `None` while it starts.
    fn can_delete_chunks(&self) -> Option<bool>;

    /// How many edits of a sender wait behind the running one.
    fn waiting(&self, whose: Sender) -> usize;

    /// Ends the running edit of a sender, or the deletion of chunks, and drops those that wait
    /// behind it. Answers how many it dropped, `None` if nothing was running.
    fn cancel(&self, whose: Sender) -> Option<usize>;

    /// Lets the server know the first words of the commands that the settings ask for now. Takes
    /// effect with the next tick.
    fn change_names(&self);

    /// Greets the player's client mod for outlines again and sends it the selection. Whether it has
    /// said before that it is there.
    fn greet_client_mod(&self) -> bool;
}

/// A hand of a player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hand {
    /// The one that clicks first.
    Main,
    /// The other one.
    Off,
}

impl Hand {
    /// The one a flag for the off hand means.
    pub const fn of(is_off: bool) -> Self {
        if is_off { Self::Off } else { Self::Main }
    }

    /// Its slot, as `/item` names it.
    pub const fn slot(self) -> &'static str {
        match self {
            Self::Main => "weapon.mainhand",
            Self::Off => "weapon.offhand",
        }
    }
}

/// Knows the players the server has seen. From any thread; does not wait for anybody.
pub trait PlayerNames: std::fmt::Debug + Send + Sync {
    /// The name of a player.
    fn name(&self, id: u128) -> Option<String>;

    /// The player with a name, in any case.
    fn id(&self, name: &str) -> Option<u128>;
}

/// What all edits do now and what that costs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Activity {
    /// Those that have begun.
    pub running: Vec<RunningEdit>,
    /// How many have not.
    pub waiting: usize,
    /// The blocks that all of them change per second.
    pub blocks_per_second: u64,
    /// Their time per tick on the thread of the world where they take the most, in milliseconds.
    pub tick_ms: f64,
    /// The bytes they hold together.
    pub memory: usize,
    /// How many they may hold.
    pub memory_limit: usize,
}

/// An edit that has begun.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunningEdit {
    /// Whose it is.
    pub whose: Sender,
    /// The name of the player, if the server knows it and was asked for it.
    pub name: Option<String>,
    /// The id of the world.
    pub world: String,
    /// Whether it only looks at the world so far.
    pub is_reading: bool,
    /// How much of that is done, or of the edit.
    pub percent: u64,
    /// Blocks changed so far.
    pub changed: u64,
    /// The time since it has begun.
    pub seconds: u64,
}

/// What there is to know about a block besides its state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Look {
    /// The light of the sky and that of blocks, 0 to 15.
    pub light: [u32; 2],
    /// The same in the block above; `None` at the top of the world.
    pub light_above: Option<[u32; 2]>,
    /// The id of the biome.
    pub biome: String,
    /// The data of its block entity as text, if it has one.
    pub data: Option<String>,
}

/// Something the game has a list of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Registry {
    /// Blocks.
    Blocks,
    /// Items.
    Items,
}

/// How much happens in a loaded chunk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChunkState {
    /// Nothing.
    Loaded,
    /// Blocks tick.
    BlocksTick,
    /// Blocks and entities tick.
    AllTicks,
}

/// What the server tells about a chunk.
pub struct ChunkFacts {
    /// How much happens in it.
    pub state: ChunkState,
    /// Its block entities.
    pub block_entities: usize,
    /// Its entities, players among them.
    pub entities: usize,
    /// Finds out how many ticks players have spent in it. Takes a moment, so not for a tick.
    pub inhabited: Box<dyn FnOnce() -> Option<u64> + Send>,
}

impl std::fmt::Debug for ChunkFacts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChunkFacts")
            .field("state", &self.state)
            .field("block_entities", &self.block_entities)
            .field("entities", &self.entities)
            .finish_non_exhaustive()
    }
}

/// What a command wants to happen.
pub enum Outcome {
    /// Answer the sender, one message per line.
    Reply(Vec<Message>),
    /// Show the player what a click has done, where the settings want it.
    Hint(Message),
    /// Work off the tick and answer the sender then.
    Later(Job),
    /// Work off the tick for as long as it takes, in small steps.
    Work {
        /// What there is to do.
        task: Box<dyn Task>,
        /// Whether it needs the result of the sender's edits so far.
        after_edits: bool,
    },
    /// Change the world. The result is told when the edit is over.
    Edit(NewEdit),
    /// Take edits back or repeat them. The result is told when the last one is over.
    Replay(NewReplay),
    /// Delete chunks. The result is told when they are gone.
    DeleteChunks(NewDeletion),
    /// Bring deleted chunks back. The result is told then.
    RestoreChunks(NewRestoring),
    /// Delete the history of a sender when their edits before this are over.
    ClearHistory(Sender),
    /// Give the player an item.
    Give {
        /// Its id.
        item: String,
        /// What the player is told then.
        done: Message,
        /// What the player is told when there is no free slot.
        full: Message,
    },
    /// Take the player elsewhere.
    Move(Move),
    /// Run commands as the sender, who needs the permission for each.
    Commands(Vec<CommandsAt>),
    /// Ask another plugin what a click with its brush does, off the tick, and go on then.
    Ask(Question<Self>),
}

/// Commands to run at a place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandsAt {
    /// The id of the world.
    pub world: String,
    /// What is selected before.
    pub area: BlockBox,
    /// The commands one after the other, without a slash in front unless they have two.
    pub lines: Vec<String>,
}

/// Puts a player into the middle of a block, with the feet at its bottom. They look where they
/// looked before.
#[derive(Clone, Debug)]
pub struct Move {
    /// The id of the world.
    pub world: String,
    /// The block.
    pub to: BlockPos,
    /// Whether they fly there; only for those who may.
    pub flies: bool,
    /// What they are told then.
    pub told: Option<Message>,
}

impl Move {
    /// To a block, and nothing else.
    pub const fn to(world: String, to: BlockPos) -> Self {
        Self {
            world,
            to,
            flies: false,
            told: None,
        }
    }
}

/// An edit a command has asked for.
#[derive(Debug)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "choices that have nothing to do with each other"
)]
pub struct NewEdit {
    /// The id of the world.
    pub world: String,
    /// What it does.
    pub operation: Operation,
    /// What it does to entities.
    pub entities: Option<Box<dyn EntityOperation>>,
    /// The most blocks it may change.
    pub limit: Option<u64>,
    /// Whether chunks that never were are generated.
    pub generate: bool,
    /// Whether a part of what was meant lies above or below the world.
    pub outside: bool,
    /// Whether it goes before large edits.
    pub urgency: Urgency,
    /// Whether only what went wrong and what `tell` answers is told, as for
    /// clicks.
    pub is_quiet: bool,
    /// Whether the blocks it replaces drop as if the player had broken them.
    pub drops: bool,
    /// Which blocks get the updates of the game once all of them are there.
    pub updates: Option<Updates>,
    /// What the history notes; `None` for an edit that cannot be taken back.
    pub recording: Option<Recording>,
    /// What is told when it is over, in place of [`finished`](crate::edit::finished).
    pub tell: Option<Tell>,
    /// Tells whether the global masks have kept all blocks out.
    pub kept_out: KeptOut,
    /// Where the player goes when it is over, unless something of it was left out.
    pub then: Option<Move>,
}

/// Makes the answer from the result of an edit.
pub struct Tell(Told);

type Told = Box<dyn FnOnce(&Summary) -> Vec<Message> + Send>;

impl Tell {
    /// An answer of its own. The closure can get what the operation has found from a value both
    /// share.
    pub fn new(tell: impl FnOnce(&Summary) -> Vec<Message> + Send + 'static) -> Self {
        Self(Box::new(tell))
    }

    /// The answer.
    pub fn about(self, summary: &Summary) -> Vec<Message> {
        (self.0)(summary)
    }
}

impl std::fmt::Debug for Tell {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Tell")
    }
}

/// What the history notes about an edit besides its blocks, and how much it may keep.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recording {
    /// The command as typed.
    pub command: String,
    /// The blocks the edit is about.
    pub bounds: BlockBox,
    /// The limits of the sender.
    pub keep: KeepLimits,
}

/// Edits to take back or to repeat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NewReplay {
    /// Whose edits.
    pub whose: Sender,
    /// Which of the two.
    pub direction: Direction,
    /// How many.
    pub times: u32,
}

/// Chunks to delete.
#[derive(Clone, Debug)]
pub struct NewDeletion {
    /// The id of the world.
    pub world: String,
    /// All chunks in which it has blocks.
    pub shape: Arc<dyn Shape>,
    /// Only those that were not saved for so many milliseconds.
    pub unsaved_ms: Option<u64>,
}

/// Deleted chunks to bring back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewRestoring {
    /// The id of the world.
    pub world: String,
    /// Those of which deletion: 1 for the last one of the world.
    pub number: usize,
}

/// Work in the background: files, long computing.
pub type Job = Box<dyn FnOnce(&dyn Host) -> Vec<Message> + Send>;

/// Long work off the tick, such as a large file. Dropped half done when the server stops.
pub trait Task: Send {
    /// Goes on for some milliseconds at most. Answers what the sender is told once all is done.
    fn step(&mut self) -> Option<Vec<Message>>;

    /// Whether [`wait`](Self::wait) has to come before the first step.
    fn waits(&self) -> bool {
        false
    }

    /// Waits for somebody else, such as a server in the web. Runs once, on a thread that has nothing
    /// else to do. `show` is for what a player may be shown meanwhile, as often as there is something
    /// new.
    fn wait(&mut self, _show: &mut dyn FnMut(Message)) {}

    /// What a player may be shown meanwhile, if it takes long.
    fn progress(&self) -> Option<Message> {
        None
    }

    /// What follows once [`step`](Self::step) has answered, such as the edit it was for.
    fn next(&mut self) -> Option<Next> {
        None
    }
}

/// How a command goes on after a [`Task`], see [`Call::later`](crate::Call::later).
pub type Next = Box<dyn FnOnce(&dyn Host) -> Outcome + Send>;

impl NewEdit {
    /// Tells a line more when it is over.
    pub fn add_line(&mut self, line: Message) {
        let (outside, is_recorded) = (self.outside, self.recording.is_some());
        let tell = self.tell.take();
        self.tell = Some(Tell::new(move |summary| {
            let mut lines = match tell {
                Some(tell) => tell.about(summary),
                None => finished(summary, outside, is_recorded),
            };
            lines.push(line);
            lines
        }));
    }
}

impl Outcome {
    /// Begins with a task at once.
    pub fn now(task: impl Task + 'static) -> Self {
        Self::Work {
            task: Box::new(task),
            after_edits: false,
        }
    }

    /// Answers with one line.
    pub fn reply(message: Message) -> Self {
        Self::Reply(vec![message])
    }

    /// Does nothing and says nothing.
    pub const fn nothing() -> Self {
        Self::Reply(Vec::new())
    }
}

impl std::fmt::Debug for Outcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Reply(lines) => f.debug_tuple("Reply").field(lines).finish(),
            Self::Hint(line) => f.debug_tuple("Hint").field(line).finish(),
            Self::Later(_) => f.write_str("Later"),
            Self::Work { .. } => f.write_str("Work"),
            Self::Give { item, .. } => f.debug_tuple("Give").field(item).finish(),
            Self::Move(there) => there.fmt(f),
            Self::Commands(all) => f.debug_tuple("Commands").field(all).finish(),
            Self::Ask(question) => question.fmt(f),
            Self::Edit(edit) => f.debug_tuple("Edit").field(edit).finish(),
            Self::Replay(replay) => f.debug_tuple("Replay").field(replay).finish(),
            Self::DeleteChunks(chunks) => f.debug_tuple("DeleteChunks").field(chunks).finish(),
            Self::RestoreChunks(chunks) => f.debug_tuple("RestoreChunks").field(chunks).finish(),
            Self::ClearHistory(whose) => f.debug_tuple("ClearHistory").field(whose).finish(),
        }
    }
}

/// How a command ends.
pub type Answer = Result<Outcome, Failure>;

/// Why a command does nothing.
#[derive(Clone, Debug)]
pub enum Failure {
    /// Something is wrong; the player is told what.
    Wrong(command::Failure),
    /// The player has to confirm it first; the message says why.
    Confirm {
        /// What is about to happen.
        why: Message,
        /// How long it waits, in seconds.
        seconds: u32,
    },
    /// Another command shall run instead, which the player has confirmed.
    Confirmed(&'static Command, String),
}

impl From<command::Failure> for Failure {
    fn from(failure: command::Failure) -> Self {
        Self::Wrong(failure)
    }
}

impl From<Fault> for Failure {
    fn from(fault: Fault) -> Self {
        Self::Wrong(fault.into())
    }
}

impl From<Message> for Failure {
    fn from(message: Message) -> Self {
        Self::Wrong(message.into())
    }
}
