//! Helpers for the tests of commands: a server, and texts as a player sees them. The tests of
//! the lists are here too; they cover every command by themselves.

pub mod world;

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use souledit_core::common::biome::BiomeTable;
use souledit_core::common::pos::BlockPos;
use souledit_core::common::state::StateId;
use souledit_core::common::testing::Rng;
use souledit_core::mask::Mask;
use souledit_core::op::{Reach, TreePlanner, TreeSite};
use souledit_core::parse::Context;
use souledit_core::sim::states;
use souledit_core::trace::Sight;

use crate::common::args::{Reader, Role};
use crate::common::caller::{Caller, Tables, View, WorldName};
use crate::common::config::Problem;
use crate::common::message::{Content, Message};
use crate::common::testing::{Somebody, folder, pick};
use crate::mobs::{MobKind, MobKinds};
use crate::session::Sender;
use crate::{
    AREAS, About, Command, Host, NewEdit, NewReplay, Outcome, Registry, Root, State, commands, run,
    run_group, use_brush,
};

/// A few blocks and biomes.
pub fn tables() -> Tables {
    Tables {
        states: Arc::new(states()),
        biomes: Arc::new(BiomeTable::new(["minecraft:plains", "minecraft:desert"])),
        entity_types: Arc::new([]),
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

/// A server with one sender: a player at 10, 64, -5 who looks south.
pub struct Server {
    pub state: Arc<State>,
    pub sender: Sender,
    pub now_ms: u64,
    /// Permissions the sender does not have.
    pub denied: Vec<&'static str>,
    /// Edits of the sender that wait.
    pub waiting: usize,
    /// Whose edits were cancelled.
    pub cancelled: Cell<Option<Sender>>,
    /// The item in the hand.
    pub held: Option<&'static str>,
    /// Where the view ends.
    pub sight: Option<Sight>,
    /// Whether the sneak key is held.
    pub sneaking: bool,
    /// How far the player looked last, and through a mask that reads so far.
    pub looked: Cell<Option<(u32, Reach)>>,
    /// The edits that commands have asked for.
    pub edits: RefCell<Vec<NewEdit>>,
    /// What commands wanted to take back or repeat.
    pub replays: RefCell<Vec<NewReplay>>,
    /// Whose history was deleted.
    pub cleared: Cell<Option<Sender>>,
    context: OnceCell<Context>,
    folder: PathBuf,
}

impl Server {
    pub fn new(name: &str) -> Self {
        let folder = folder(name);
        let (state, problems) = State::open(folder.clone(), 64 << 20);
        assert_eq!(problems, []);
        let server = Self {
            state: Arc::new(state),
            sender: Sender::Player(1),
            now_ms: 0,
            denied: Vec::new(),
            waiting: 0,
            cancelled: Cell::new(None),
            held: None,
            sight: None,
            sneaking: false,
            looked: Cell::new(None),
            edits: RefCell::default(),
            replays: RefCell::default(),
            cleared: Cell::new(None),
            context: OnceCell::new(),
            folder,
        };
        let slot = server.state.sessions.join(server.sender);
        server.state.load_session(&slot, SystemTime::now()).unwrap();
        server
    }

    /// Replaces `config.toml` and reloads it.
    pub fn configure(&self, text: &str) {
        self.write("config.toml", text);
        assert_eq!(self.state.reload(), []);
    }

    /// Writes a file into the plugin's folder.
    pub fn write(&self, name: &str, text: &str) {
        std::fs::write(self.folder.join(name), text).unwrap();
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
            (Root::Group(group, _), None) => self.lines(run_group(group, self)),
            (Root::Command(_), None) => unreachable!(),
        }
    }

    /// What a player gets who clicks with an item.
    pub fn click(&self, item: &str) -> Vec<String> {
        self.lines(use_brush(item, self.sender, &self.state, self))
    }

    fn lines(&self, outcome: Outcome) -> Vec<String> {
        let messages = match outcome {
            Outcome::Reply(messages) => messages,
            Outcome::Hint(message) => vec![message],
            Outcome::Later(job) => job(self),
            Outcome::Give { item, done, full } => vec![Message::text(item), done, full],
            Outcome::Edit(edit) => {
                self.edits.borrow_mut().push(edit);
                Vec::new()
            }
            Outcome::Replay(replay) => {
                self.replays.borrow_mut().push(replay);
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

impl Caller for Server {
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
        Somebody { body: None }.worlds()
    }

    fn context(&self) -> Option<&Context> {
        Some(self.context.get_or_init(|| {
            let session = self.state.sessions.get(self.sender);
            session.with(|session| session.context(&tables(), "minecraft:overworld", 1))
        }))
    }
}

impl Host for Server {
    fn about(&self) -> About {
        About {
            version: "1.2.3",
            format: "native",
            server: "Soulshale 0.1.0 for Minecraft 26.4.1".to_owned(),
        }
    }

    fn may(&self, node: &str) -> bool {
        !self.denied.contains(&node)
    }

    fn world(&self) -> Option<String> {
        matches!(self.sender, Sender::Player(_)).then(|| "minecraft:overworld".to_owned())
    }

    fn now_ms(&self) -> u64 {
        self.now_ms
    }

    fn tick_ms(&self) -> Option<f64> {
        Some(3.25)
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

    fn target(&self, range: u32) -> Option<BlockPos> {
        (range == 300).then(|| BlockPos::new(20, 70, 5))
    }

    fn sight(&self, range: u32, mask: &dyn Mask) -> Option<Sight> {
        self.looked.set(Some((range, mask.reach())));
        self.sight
    }

    fn held(&self) -> Option<String> {
        self.held.map(str::to_owned)
    }

    fn is_sneaking(&self) -> bool {
        self.sneaking
    }

    fn trees(&self) -> Option<Arc<dyn TreePlanner>> {
        Some(Arc::new(Poles))
    }

    fn mob_kinds(&self) -> Option<Arc<dyn MobKinds>> {
        Some(Arc::new(Farm))
    }

    fn heights(&self, _: &str) -> Option<RangeInclusive<i32>> {
        Some(-64..=319)
    }

    fn player(&self, name: &str) -> Option<Sender> {
        (name == "other").then_some(Sender::Player(2))
    }

    fn waiting(&self, _: Sender) -> usize {
        self.waiting
    }

    fn cancel(&self, whose: Sender) -> Option<usize> {
        self.cancelled.set(Some(whose));
        (self.waiting > 0).then(|| self.waiting - 1)
    }

    fn reload_texts(&self) -> Vec<Problem> {
        crate::common::overrides::load(&self.state.texts()).1
    }
}

/// A message in English. Fails when a text is missing or takes another number of arguments.
pub fn english(message: &Message) -> String {
    check(message);
    message.render(&|key| text("en_us", key))
}

fn check(message: &Message) {
    match &message.content {
        Content::Text(_) => {}
        Content::Parts(parts) => parts.iter().for_each(check),
        Content::Key(key, args) => {
            let text = text("en_us", key).unwrap_or_else(|| panic!("{key} has no text"));
            let places = text.replace("%%", "").matches("%s").count();
            assert_eq!(places, args.len(), "{key}: {text}");
            args.iter().for_each(check);
        }
    }
}

fn text(locale: &str, key: &str) -> Option<String> {
    let area = key.split('.').next()?;
    texts(area, locale).remove(&format!("souledit.{key}"))
}

fn texts(area: &str, locale: &str) -> BTreeMap<String, String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../lang")
        .join(area)
        .join(locale)
        .with_extension("json");
    let json = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&json).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The text keys written in the source files below a folder.
fn keys_in_code(folder: &Path, areas: &BTreeSet<&str>, keys: &mut BTreeSet<String>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            keys_in_code(&path, areas, keys);
            continue;
        }
        let source = std::fs::read_to_string(&path).unwrap();
        // The pieces between two quotes; a key holds none itself.
        for text in source.split('"') {
            let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || "-.".contains(c);
            let area = text.split_once('.').map(|(area, _)| area);
            if area.is_some_and(|area| areas.contains(area)) && text.chars().all(plain) {
                keys.insert(text.to_owned());
            }
        }
    }
}

#[test]
fn every_text_exists_and_is_used() {
    let areas: BTreeSet<&str> = AREAS
        .iter()
        .map(|(area, _)| *area)
        .chain(["common"])
        .collect();
    let mut used = BTreeSet::new();
    keys_in_code(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &areas,
        &mut used,
    );
    for command in commands() {
        // The beginning of the keys of a command need not be a key itself.
        if text("en_us", command.text).is_none() {
            used.remove(command.text);
        }
        used.insert(format!("{}.help", command.text));
        let letters = command
            .params
            .iter()
            .filter_map(|param| match param.shape.role() {
                Role::Switch(letter) | Role::Setting(letter) => Some(letter),
                _ => None,
            });
        used.extend(letters.map(|letter| format!("{}.flag-{letter}", command.text)));
    }
    // Settings are named alike.
    let settings = include_str!("../../../package/config.toml");
    let is_setting = |key: &str| {
        let (table, name) = key.split_once('.').unwrap_or_default();
        settings.contains(&format!("\n[{table}]\n")) && settings.contains(&format!("\n{name} = "))
    };
    used.retain(|key| !is_setting(key));
    let used: BTreeSet<String> = used.iter().map(|key| format!("souledit.{key}")).collect();
    let texts: BTreeSet<String> = areas
        .iter()
        .flat_map(|area| texts(area, "en_us").into_keys())
        .collect();
    let missing: Vec<_> = used.difference(&texts).collect();
    let unused: Vec<_> = texts.difference(&used).collect();
    assert!(
        missing.is_empty() && unused.is_empty(),
        "missing {missing:?}, unused {unused:?}"
    );
}

#[test]
fn every_command_and_flag_is_explained() {
    for command in commands() {
        english(&command.help());
        for param in command.params {
            if let Some(kind) = param.shape.kind() {
                english(&kind.explain());
            }
            if let Role::Switch(letter) | Role::Setting(letter) = param.shape.role() {
                english(&command.flag_help(letter));
            }
        }
    }
}

#[test]
fn names_of_commands_are_unique() {
    let mut names = BTreeSet::new();
    let mut groups = BTreeSet::new();
    for command in commands() {
        assert_ne!(command.names, [""; 0]);
        let mut add = |group: &str, name: &str| {
            let name = (group.to_owned(), name.to_owned());
            assert!(names.insert(name.clone()), "{name:?} is taken");
        };
        command.familiar.iter().for_each(|name| add("", name));
        let group = command.group.map_or("", |group| group.names[0]);
        command.names.iter().for_each(|name| add(group, name));
        if let Some(group) = command.group
            && groups.insert(group.names)
        {
            let all = group.names.iter().chain(group.familiar);
            all.for_each(|name| add("", name));
        }
    }
}

#[test]
fn permissions_follow_the_scheme() {
    for command in commands() {
        let node = command.permission;
        let words = node.strip_prefix("souledit.").unwrap_or_default();
        let valid = |c: char| c.is_ascii_lowercase() || c == '-';
        assert!(
            words
                .split('.')
                .all(|word| !word.is_empty() && word.chars().all(valid)),
            "{node}"
        );
    }
}

#[test]
fn defaults_are_valid_and_letters_unique() {
    let player = Server::new("defaults");
    for command in commands() {
        let mut letters = BTreeSet::new();
        for param in command.params {
            if let Role::Default(text) = param.shape.role() {
                assert!(param.shape.kind().unwrap().fits(text, &player), "{text}");
            }
            if let Some(letter) = param.shape.role().letter() {
                assert!(letters.insert(letter), "{}: -{letter}", command.typed());
            }
        }
    }
}

#[test]
fn no_command_fails_on_random_lines() {
    const PIECES: [&str; 14] = [
        "on", "off", "-", "-p", "-h", "1", "~", ",", " ", " ", "\"", "[", "player", "é",
    ];
    let server = Server::new("random");
    let mut random = Rng::new(16);
    for command in commands() {
        for _ in 0..500 {
            let line: String = (0..random.below(8))
                .map(|_| pick(&mut random, &PIECES))
                .collect();
            crate::suggest(command, &line, &server);
            if Reader::new(command.params, &line, &server).is_ok() {
                server.run(command, &line);
            }
        }
    }
}
