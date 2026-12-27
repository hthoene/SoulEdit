//! Helpers for the tests of commands: a server, and texts as a player sees them. The tests of
//! the lists are here too; they cover every command by themselves.

pub mod world;

use std::cell::{Cell, OnceCell, RefCell};
use std::ops::RangeInclusive;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::SystemTime;

use souledit_core::common::biome::BiomeTable;
use souledit_core::common::context::{BlockContent, NoBlock};
use souledit_core::common::pos::{BlockBox, BlockPos, ChunkPos};
use souledit_core::common::section::SectionContent;
use souledit_core::common::state::StateId;
use souledit_core::common::tables::{Placeable, Tables};
use souledit_core::mask::Mask;
use souledit_core::op::{
    Generated, Planned, Planner, Reach, Terrain, TreePlanner, TreeSite, Trouble,
};
use souledit_core::sim::{Renaming, SimWorld, states};
use souledit_core::snapshot::{ServerBackups, Zone};
use souledit_core::trace::Sight;
use souledit_core::upgrade::Upgrade;
use souledit_core::world::{Entity, OldWorld as _};
use soulkit::command::caller::{About, Caller, OnlinePlayer, Sender, View, WorldName};
use soulkit::command::run::suggest;
use soulkit::command::spec::{Root, all};
use soulkit::files::Problem;
use soulkit::message::Message;
use soulkit::report::{AboutServer, Troubles};
use soulkit::testing::{English, Rng, Somebody, check_commands, check_languages, folder};

use crate::blocks::narrow;
use crate::brush::Question;
use crate::mobs::{MobKind, MobKinds};
use crate::session::Session;
use crate::web::Web;
use crate::{
    Activity, COMMANDS, ChunkFacts, ChunkState, Click, ClipboardRoom, Command, CommandsAt, Hand,
    Host, Look, NewDeletion, NewEdit, NewReplay, NewRestoring, Outcome, Own, PlayerNames,
    RENAMED_TEXTS, Reader, Registry, RunningEdit, SoulEdit, State, click, run, taker,
};

pub static ENGLISH: LazyLock<English> = LazyLock::new(|| {
    English::read(
        "souledit",
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../lang"),
    )
    .renamed(RENAMED_TEXTS)
});

/// A few blocks and biomes.
pub fn tables() -> Tables {
    Tables {
        states: Arc::new(states()),
        biomes: Arc::new(
            BiomeTable::new(["minecraft:plains", "minecraft:desert"])
                .with_tag("minecraft:is_dry", ["minecraft:desert"]),
        ),
        entity_types: Arc::new([]),
        placeable: Arc::new(Placeable {
            features: vec!["minecraft:geode".into(), "mod:rock".into()],
            structures: vec!["minecraft:igloo".into()],
        }),
    }
}

/// Every tree is a log. There are oaks and the elms of a data pack.
#[derive(Debug)]
struct Poles;

impl TreePlanner for Poles {
    fn plan(&self, site: &TreeSite<'_>) -> Option<Vec<(BlockPos, StateId)>> {
        let log = states().parse("oak_log").unwrap();
        ["minecraft:oak", "mod:elm"]
            .contains(&site.kind)
            .then(|| vec![(site.at, log)])
    }
}

/// A generator that makes everything of wool.
#[derive(Debug)]
struct Wool {
    trouble: Option<Trouble>,
    seeds: Arc<Mutex<Vec<Option<i64>>>>,
}

/// Wool that is planned: a block for a geode, a cow on a block for an igloo, nothing for a rock.
#[derive(Debug)]
struct Ball {
    id: String,
    trouble: Option<Trouble>,
}

impl Terrain for Wool {
    fn generate(&self, _: BlockBox, seed: Option<i64>) -> Result<Box<dyn Generated>, Trouble> {
        self.seeds.lock().unwrap().push(seed);
        match &self.trouble {
            Some(trouble) => Err(trouble.clone()),
            None => Ok(Box::new(Wool {
                trouble: None,
                seeds: Arc::default(),
            })),
        }
    }

    fn feature(&self, id: &str) -> Box<dyn Planner> {
        Box::new(Ball {
            id: id.to_owned(),
            trouble: self.trouble.clone(),
        })
    }

    fn structure(&self, id: &str, start: ChunkPos) -> Box<dyn Planner> {
        assert_eq!(start, ChunkPos::new(0, -1));
        self.feature(id)
    }
}

impl Generated for Wool {
    fn go_on(&mut self) -> Result<[u32; 2], Trouble> {
        Ok([1, 1])
    }

    fn read(&mut self, _: ChunkPos, into: &mut [SectionContent]) -> Result<(), Trouble> {
        for section in into {
            section.blocks.fill(states().parse("red_wool").unwrap());
            if let Some(biomes) = &mut section.biomes {
                biomes.fill(tables().biomes.find("desert").unwrap());
            }
        }
        Ok(())
    }

    fn entities(&self, _: ChunkPos) -> Result<Vec<Entity>, Trouble> {
        Ok(vec![world::entity(1, "cow", [1.5, 1.5, 1.5])])
    }

    fn unsettled(&self, _: ChunkPos) -> Result<Vec<BlockPos>, Trouble> {
        Ok(Vec::new())
    }
}

impl Planner for Ball {
    fn lay_out(&mut self) -> Result<Option<BlockBox>, Trouble> {
        self.trouble.clone().map_or(Ok(None), Err)
    }

    fn copy(&mut self, _: BlockBox) -> Result<bool, Trouble> {
        Ok(true)
    }

    fn plan(&mut self, at: BlockPos, _: u64) -> Result<Planned, Trouble> {
        let wool = states().parse("red_wool").unwrap();
        let mut planned = Planned::default();
        if self.id != "mod:rock" {
            planned.blocks.push((at, wool));
        }
        if self.id == "minecraft:igloo" {
            let [x, y, z] = [at.x, at.y + 1, at.z].map(f64::from);
            planned.entities.push(world::entity(1, "cow", [x, y, z]));
        }
        Ok(planned)
    }

    fn unsettled(&self) -> Result<Vec<BlockPos>, Trouble> {
        Ok(Vec::new())
    }
}

/// Cows, bats, squids and zombies.
#[derive(Debug)]
struct Farm;

impl MobKinds for Farm {
    fn of(&self, id: &str) -> MobKind {
        match id {
            "minecraft:zombie" | "minecraft:vex" => MobKind::Monster,
            "minecraft:cow" | "minecraft:wolf" => MobKind::Animal,
            "minecraft:bat" => MobKind::Ambient,
            "minecraft:squid" => MobKind::Water,
            _ => MobKind::Other,
        }
    }
}

/// The sender, the other player and one who is not in the game.
#[derive(Debug)]
struct Players;

const PLAYERS: [(u128, &str); 3] = [(1, "builder"), (2, "other"), (3, "gone")];

impl PlayerNames for Players {
    fn name(&self, id: u128) -> Option<String> {
        let mut all = PLAYERS.into_iter();
        Some(all.find(|(of, _)| *of == id)?.1.to_owned())
    }

    fn id(&self, name: &str) -> Option<u128> {
        let mut all = PLAYERS.into_iter();
        Some(all.find(|(_, of)| of.eq_ignore_ascii_case(name))?.0)
    }
}

/// The names of its blocks and biomes.
pub fn names() -> souledit_core::history::Tables {
    tables().into()
}

/// A server with one sender: a player at 10, 64, -5 who looks south.
pub struct Server {
    pub state: Arc<State>,
    pub sender: Sender,
    pub now_ms: u64,
    /// What random choices are made of.
    pub seed: Cell<u64>,
    /// Permissions the sender does not have.
    pub denied: Vec<&'static str>,
    /// Permissions the other player has.
    pub others_have: Vec<&'static str>,
    /// Players who are in the game while their session is still being read.
    pub arriving: Vec<u128>,
    /// Edits of the sender that wait.
    pub waiting: usize,
    /// What the edits of all do.
    pub activity: Activity,
    /// Whether the server got new first words.
    pub has_new_names: Cell<bool>,
    /// Whether the player has the client mod for outlines.
    pub has_client_mod: bool,
    /// Whose edits were cancelled.
    pub cancelled: Cell<Option<Sender>>,
    /// The item in the main hand.
    pub held: Option<&'static str>,
    /// The one in the other hand.
    pub off_hand: Option<&'static str>,
    /// The blocks of the items in the slots.
    pub items: Vec<(&'static str, &'static str)>,
    /// Which slots and blocks were read.
    pub read: RefCell<Vec<String>>,
    /// Where the view ends.
    pub sight: Option<Sight>,
    /// Whether the sneak key is held.
    pub sneaking: bool,
    /// Whether the player may fly.
    pub may_fly: bool,
    /// The region a protection plugin names.
    pub allowed_region: Option<&'static str>,
    /// Whether the player flew when they were put somewhere last.
    pub flies: Cell<bool>,
    /// The blocks of the world.
    pub world: SimWorld,
    /// Where the player was put last.
    pub moved: RefCell<Option<(String, BlockPos)>>,
    /// How far the player looked last, and through a mask that reads so far.
    pub looked: Cell<Option<(u32, Reach)>>,
    /// The edits that commands have asked for.
    pub edits: RefCell<Vec<NewEdit>>,
    /// What commands wanted to take back or repeat.
    pub replays: RefCell<Vec<NewReplay>>,
    /// The commands that brushes wanted to run.
    pub commands: RefCell<Vec<CommandsAt>>,
    /// What plugins were asked for clicks with their brushes.
    pub asked: RefCell<Vec<Question<Outcome>>>,
    /// Whose history was deleted.
    pub cleared: Cell<Option<Sender>>,
    /// The chunks that were to be deleted.
    pub deletions: RefCell<Vec<NewDeletion>>,
    /// Which were to be brought back.
    pub restorings: RefCell<Vec<NewRestoring>>,
    /// Whether the server can delete chunks.
    pub deletes_chunks: Option<bool>,
    /// Who talks to the web.
    pub web: Option<Arc<dyn Web>>,
    /// Why the generator gives nothing.
    pub trouble: Option<Trouble>,
    /// The seeds that were generated with.
    pub seeds: Arc<Mutex<Vec<Option<i64>>>>,
    /// How the backups of the server are reached.
    pub backups: ServerBackups,
    /// Whether the last task had to wait for edits.
    pub waited: Cell<bool>,
    own: OnceCell<Own>,
    folder: PathBuf,
}

impl Server {
    pub fn new(name: &str) -> Self {
        Self::with_memory(name, 64 << 20)
    }

    /// The same with so many bytes for clipboards.
    pub fn with_memory(name: &str, memory: usize) -> Self {
        let folder = folder(name);
        let (state, problems) = State::open(
            folder.clone(),
            folder.clone(),
            ClipboardRoom {
                memory,
                file: 1 << 30,
            },
        );
        assert_eq!(problems, []);
        let server = Self {
            state: Arc::new(state),
            sender: Sender::Player(1),
            backups: ServerBackups::default(),
            now_ms: 0,
            seed: Cell::new(1),
            denied: Vec::new(),
            others_have: Vec::new(),
            arriving: Vec::new(),
            waiting: 0,
            activity: Activity::default(),
            cancelled: Cell::new(None),
            has_new_names: Cell::new(false),
            has_client_mod: false,
            held: None,
            off_hand: None,
            items: Vec::new(),
            read: RefCell::default(),
            sight: None,
            sneaking: false,
            may_fly: false,
            allowed_region: None,
            flies: Cell::new(false),
            world: world::empty(),
            moved: RefCell::default(),
            looked: Cell::new(None),
            edits: RefCell::default(),
            replays: RefCell::default(),
            commands: RefCell::default(),
            asked: RefCell::default(),
            cleared: Cell::new(None),
            deletions: RefCell::default(),
            restorings: RefCell::default(),
            deletes_chunks: Some(true),
            web: None,
            trouble: None,
            seeds: Arc::default(),
            waited: Cell::new(false),
            own: OnceCell::new(),
            folder,
        };
        server.state.sessions.know(names());
        let slot = server.state.sessions.join(server.sender);
        server.state.load_session(&slot, SystemTime::now()).unwrap();
        server
    }

    /// The same server at a later command or click: what the texts refer to is asked again.
    #[must_use]
    pub fn again(self) -> Self {
        Self {
            own: OnceCell::new(),
            ..self
        }
    }

    /// Replaces `config.toml` and reloads it.
    pub fn configure(&self, text: &str) {
        self.write("config.toml", text);
        assert_eq!(self.state.reload(), []);
    }

    /// Writes a file into the plugin's folder.
    pub fn write(&self, name: &str, content: impl AsRef<[u8]>) {
        let path = self.folder.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }

    /// The text of the only file in a folder of the plugin's.
    pub fn written(&self, folder: &str) -> String {
        let mut files = std::fs::read_dir(self.folder.join(folder)).unwrap();
        let file = files.next().unwrap().unwrap().path();
        assert!(files.next().is_none());
        std::fs::read_to_string(file).unwrap()
    }

    /// Runs a command and returns the lines of its answer in English.
    pub fn run(&self, command: &'static Command, line: &str) -> Vec<String> {
        self.lines(run(command, line, self.sender, &self.state, self))
    }

    /// What a player gets who types a line.
    pub fn type_line(&self, line: &str) -> Vec<String> {
        let line = line.strip_prefix('/').unwrap();
        let (first, rest) = line.split_once(' ').unwrap_or((line, ""));
        let roots = self.state.roots();
        let root = &roots[first];
        let command = root
            .command(rest)
            .or_else(|| root.command(&format!("{rest} ")));
        match (root, command) {
            (_, Some((command, start))) => self.run(command, rest.get(start..).unwrap_or("")),
            (Root::Group(group, _), None) => {
                self.lines(Outcome::Reply(crate::brush::list_group(group, self)))
            }
            (Root::Command(_), None) => unreachable!(),
        }
    }

    /// What a player gets who right clicks with an item in the air.
    pub fn click(&self, item: &str) -> Vec<String> {
        let click = Click {
            is_left: false,
            on: None,
        };
        self.click_as(item, click).unwrap_or_default()
    }

    /// What a player gets who clicks with an item; `None` if the game handles it.
    pub fn click_as(&self, item: &str, made: Click) -> Option<Vec<String>> {
        let taker = taker(item, made, self.sender, &self.state, self)?;
        Some(self.lines(click(taker, item, made, self.sender, &self.state, self)))
    }

    pub(crate) fn lines(&self, outcome: Outcome) -> Vec<String> {
        let messages = match outcome {
            Outcome::Reply(messages) => messages,
            Outcome::Hint(message) => vec![message],
            Outcome::Later(job) => job(self),
            Outcome::Work {
                mut task,
                after_edits,
            } => {
                self.waited.set(after_edits);
                if task.waits() {
                    task.wait(&mut |shown| {
                        english(&shown);
                    });
                }
                let lines = loop {
                    if let Some(lines) = task.step() {
                        break lines;
                    }
                };
                let mut lines: Vec<_> = lines.iter().map(english).collect();
                if let Some(next) = task.next() {
                    lines.extend(self.lines(next(self)));
                }
                return lines;
            }
            Outcome::Give { item, done, full } => vec![Message::text(item), done, full],
            Outcome::Move(there) => {
                self.flies.set(there.flies);
                self.moved.replace(Some((there.world, there.to)));
                there.told.into_iter().collect()
            }
            Outcome::Edit(edit) => {
                self.edits.borrow_mut().push(edit);
                Vec::new()
            }
            Outcome::Replay(replay) => {
                self.replays.borrow_mut().push(replay);
                Vec::new()
            }
            Outcome::Ask(question) => {
                self.asked.borrow_mut().push(question);
                Vec::new()
            }
            Outcome::Commands(all) => {
                self.commands.borrow_mut().extend(all);
                Vec::new()
            }
            Outcome::DeleteChunks(chunks) => {
                self.deletions.borrow_mut().push(chunks);
                Vec::new()
            }
            Outcome::RestoreChunks(chunks) => {
                self.restorings.borrow_mut().push(chunks);
                Vec::new()
            }
            Outcome::ClearHistory(whose) => {
                self.cleared.set(Some(whose));
                Vec::new()
            }
        };
        messages.iter().map(english).collect()
    }
}

impl Caller<SoulEdit> for Server {
    fn sender(&self) -> Sender {
        self.sender
    }

    fn may(&self, node: &str) -> bool {
        let off = &self.state.settings().permissions;
        !off.is_off(node) && !self.denied.contains(&node)
    }

    fn world(&self) -> Option<String> {
        matches!(self.sender, Sender::Player(_)).then(|| "minecraft:overworld".to_owned())
    }

    fn players(&self) -> Vec<OnlinePlayer> {
        vec![OnlinePlayer {
            id: 2,
            name: "other".to_owned(),
        }]
    }

    fn about(&self) -> About {
        About {
            version: "1.2.3".to_owned(),
            format: "native",
            server: "Soulshale 0.1.0 for Minecraft 26.4.1".to_owned(),
        }
    }

    fn reload_texts(&self) -> Vec<Problem> {
        soulkit::texts::load(&self.state.texts()).1
    }

    fn position(&self) -> Option<BlockPos> {
        matches!(self.sender, Sender::Player(_)).then(|| BlockPos::new(10, 64, -5))
    }

    fn view(&self) -> Option<View> {
        matches!(self.sender, Sender::Player(_)).then_some(View {
            yaw: 0.0,
            pitch: 0.0,
        })
    }

    fn worlds(&self) -> Vec<WorldName> {
        Somebody::<SoulEdit>::console(Own::default()).worlds()
    }

    fn own(&self) -> &Own {
        self.own.get_or_init(|| {
            let session = self.state.sessions.get(self.sender);
            let context = |session: &Session| {
                session.context(
                    &tables(),
                    "minecraft:overworld",
                    self.position(),
                    self.seed.get(),
                )
            };
            let mut context = session.with(context);
            narrow(&mut context, &self.state, "minecraft:overworld", |node| {
                self.may(node)
            });
            Own {
                settings: self.state.settings(),
                context: Some(context),
                shelf: Some(self.state.shelf(self.sender, |node| self.may(node))),
                images: Some(self.state.images()),
                presets: session.with(|session| session.preset_names(&self.state.presets.get().0)),
                clipboards: session.with(|session| session.clipboards().cloned()),
                snapshots: Some(
                    self.state
                        .snapshots("world/dimensions/minecraft/overworld", self.backups.clone()),
                ),
                zone: Zone::default(),
            }
        })
    }
}

impl Host for Server {
    fn has(&self, whose: Sender, node: &str) -> bool {
        if whose == self.sender {
            return self.may(node);
        }
        self.others_have.contains(&node)
    }

    fn is_online(&self, player: u128) -> bool {
        self.arriving.contains(&player)
    }

    fn change_names(&self) {
        self.has_new_names.set(true);
    }

    fn greet_client_mod(&self) -> bool {
        self.has_client_mod
    }

    fn seed(&self) -> u64 {
        self.seed.get()
    }

    fn set_seed(&self, seed: u64) {
        self.seed.set(seed);
    }

    fn now_ms(&self) -> u64 {
        self.now_ms
    }

    fn tick_ms(&self) -> Option<f64> {
        Some(3.25)
    }

    fn activity(&self) -> Activity {
        self.activity.clone()
    }

    fn edit_of(&self, whose: Sender) -> Option<RunningEdit> {
        let mut running = self.activity.running.iter();
        running.find(|edit| edit.whose == whose).cloned()
    }

    fn ids(&self, registry: Registry) -> Vec<String> {
        let ids: &[&str] = match registry {
            Registry::Blocks => &[
                "minecraft:stone",
                "minecraft:oak_log",
                "minecraft:oak_planks",
            ],
            Registry::Items => &["minecraft:oak_log", "minecraft:oak_boat"],
        };
        ids.iter().map(|&id| id.to_owned()).collect()
    }

    fn registry(&self, name: &str, tags: bool) -> Option<Vec<String>> {
        match (name, tags) {
            ("minecraft:block", false) => Some(self.ids(Registry::Blocks)),
            ("minecraft:block", true) => Some(vec!["minecraft:logs".to_owned()]),
            ("minecraft:worldgen/biome", false) => Some(vec![
                "minecraft:plains".to_owned(),
                "minecraft:desert".to_owned(),
            ]),
            _ => None,
        }
    }

    fn about_server(&self) -> AboutServer {
        AboutServer {
            system: "linux x86_64".to_owned(),
            plugins: vec![("soulguard".to_owned(), "0.3.0".to_owned())],
            players: 2,
        }
    }

    fn troubles(&self) -> Troubles {
        let mut troubles = Troubles::new();
        let kind = "PermissionDenied".to_owned();
        troubles.note("reading a session file", kind, SystemTime::UNIX_EPOCH);
        troubles
    }

    fn target(&self, range: u32) -> Option<BlockPos> {
        (range == 300).then(|| BlockPos::new(20, 70, 5))
    }

    fn sight(&self, range: u32, mask: &dyn Mask) -> Option<Sight> {
        self.looked.set(Some((range, mask.reach())));
        self.sight
    }

    fn state(&self, at: BlockPos) -> Option<StateId> {
        self.world.state(at)
    }

    fn look(&self, _: BlockPos, with_data: bool) -> Option<Look> {
        Some(Look {
            light: [15, 0],
            light_above: Some([14, 3]),
            biome: "minecraft:plains".to_owned(),
            data: with_data.then(|| "{Items:[]}".to_owned()),
        })
    }

    fn can_delete_chunks(&self) -> Option<bool> {
        self.deletes_chunks
    }

    fn held(&self, hand: Hand) -> Option<String> {
        let held = match hand {
            Hand::Main => self.held,
            Hand::Off => self.off_hand,
        };
        held.map(str::to_owned)
    }

    fn item_block(&self, slot: &str) -> Result<BlockContent, NoBlock> {
        self.read.borrow_mut().push(slot.to_owned());
        if !matches!(self.sender, Sender::Player(_)) {
            return Err(NoBlock::NoPlayer);
        }
        let item = self.items.iter().find(|(place, _)| *place == slot);
        let (_, block) = item.ok_or(NoBlock::Empty)?;
        let state = states().parse(block).unwrap();
        Ok(BlockContent { state, data: None })
    }

    fn block_in(&self, world: &str, at: BlockPos) -> Option<BlockContent> {
        self.read.borrow_mut().push(world.to_owned());
        let state = self.world.state(at).filter(|_| world == world::WORLD)?;
        Some(BlockContent { state, data: None })
    }

    fn allowed_region(&self) -> Option<soulkit::selection::Selection> {
        self.allowed_region?.parse().ok()
    }

    fn may_fly(&self) -> bool {
        self.may_fly
    }

    fn is_sneaking(&self) -> bool {
        self.sneaking
    }

    fn trees(&self) -> Option<Arc<dyn TreePlanner>> {
        Some(Arc::new(Poles))
    }

    fn terrain(&self, _: &str) -> Option<Arc<dyn Terrain>> {
        Some(Arc::new(Wool {
            trouble: self.trouble.clone(),
            seeds: Arc::clone(&self.seeds),
        }))
    }

    fn mob_kinds(&self) -> Option<Arc<dyn MobKinds>> {
        Some(Arc::new(Farm))
    }

    fn names(&self) -> Arc<dyn PlayerNames> {
        Arc::new(Players)
    }

    fn upgrade(&self) -> Option<Arc<dyn Upgrade>> {
        Some(Arc::new(Renaming::new(1)))
    }

    fn web(&self) -> Option<Arc<dyn Web>> {
        self.web.clone()
    }

    fn heights(&self, world: &str) -> Option<RangeInclusive<i32>> {
        (world != world::GONE).then_some(-64..=319)
    }

    fn chunk(&self, at: ChunkPos) -> Option<ChunkFacts> {
        (at == ChunkPos::new(0, -1)).then(|| ChunkFacts {
            state: ChunkState::AllTicks,
            block_entities: 3,
            entities: 12,
            inhabited: Box::new(|| Some(20 * (2 * 3_600 + 5 * 60 + 7))),
        })
    }

    fn waiting(&self, _: Sender) -> usize {
        self.waiting
    }

    fn cancel(&self, whose: Sender) -> Option<usize> {
        self.cancelled.set(Some(whose));
        (self.waiting > 0).then(|| self.waiting - 1)
    }
}

/// A message in English. Fails when a text is missing or takes another number of arguments.
pub fn english(message: &Message) -> String {
    ENGLISH.text(message)
}

#[test]
fn commands_and_texts_are_complete() {
    let context = Server::new("complete").own().clone();
    // The core has texts as well.
    let source = concat!(env!("CARGO_MANIFEST_DIR"), "/..");
    check_commands(COMMANDS, &Somebody::player(context), &ENGLISH, source);
    check_languages(concat!(env!("CARGO_MANIFEST_DIR"), "/../../lang"));
}

#[test]
fn no_command_fails_on_random_lines() {
    const PIECES: [&str; 14] = [
        "on", "off", "-", "-p", "-h", "1", "~", ",", " ", " ", "\"", "[", "player", "é",
    ];
    let server = Server::new("random");
    let mut random = Rng::new(16);
    for command in all(COMMANDS) {
        for _ in 0..500 {
            let line: String = (0..random.below(8))
                .filter_map(|_| random.pick(&PIECES).copied())
                .collect();
            suggest(command, &line, &server);
            if Reader::new(command.params, &line, &server).is_ok() {
                server.run(command, &line);
            }
        }
    }
}
