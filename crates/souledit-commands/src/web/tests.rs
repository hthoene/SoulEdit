//! The commands that take web addresses, with a web that does what a test wants.

use std::collections::BTreeMap;
use std::io::{Read as _, Write as _};
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;

use souledit_core::common::nbt::{Limits, Tag, parse, write_named};
use souledit_core::common::pos::BlockPos;
use souledit_core::common::state::Direction;
use souledit_core::sim::{SimWorld, png};
use souledit_core::trace::Sight;
use souledit_core::world::OldWorld as _;

use super::*;
use crate::permissions::EXTRA;
use crate::preview::{Next, Watch};
use crate::session::Preview;
use crate::testing::Server;
use crate::testing::world::{at, block, carry_out, empty, put, run, select};
use crate::{Click, Outcome};

/// Where the test puts files.
const FROM: &str = "https://files.example.com";
const WEB: &str = "web.allowed-hosts = ['files.example.com']\n\
                   web.destinations = { main = 'https://up.example.com/new?key=secret' }\n";
/// The outcome of something that takes more than one line.
type Answer = Box<dyn Fn() -> Result<String, WebError> + Send + Sync>;

/// What the web has, by address.
#[derive(Default)]
struct Fake {
    files: BTreeMap<String, Vec<u8>>,
    /// What the place of the operator answers.
    answer: Option<Answer>,
    /// The addresses that were asked, and the names of the files that were sent.
    seen: Mutex<Vec<String>>,
    /// The last file that was sent.
    sent: Mutex<Vec<u8>>,
    /// Whether the player cancels each transfer.
    cancels: AtomicBool,
}

impl fmt::Debug for Fake {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Fake")
    }
}

impl Fake {
    fn take_seen(&self) -> Vec<String> {
        std::mem::take(&mut *self.seen.lock().unwrap())
    }
}

impl Web for Fake {
    fn fetch(
        &self,
        from: &Address,
        bounds: &Bounds,
        into: &mut File,
        each: &mut dyn FnMut(u64),
    ) -> Result<(), WebError> {
        self.seen.lock().unwrap().push(from.to_string());
        if self.cancels.load(Relaxed) {
            bounds.stop.stop();
            return Err(WebError::Stopped);
        }
        let file = self.files.get(&from.to_string());
        let file = file.ok_or(WebError::Status(404))?;
        if file.len() as u64 > bounds.bytes {
            return Err(WebError::TooLarge);
        }
        each(1);
        into.write_all(file).map_err(WebError::Disk)
    }

    fn send(&self, to: &Address, _: &Bounds, mut what: Upload) -> Result<String, WebError> {
        assert_eq!(to.host(), "up.example.com");
        let mut sent = self.sent.lock().unwrap();
        sent.clear();
        what.file.read_to_end(&mut sent).unwrap();
        let seen = format!("{} {}", what.name, what.format);
        self.seen.lock().unwrap().push(seen);
        self.answer.as_ref().unwrap()()
    }
}

/// A server that has a schematic, an image and rubbish on the web, and allows nothing yet.
fn server(name: &str) -> (Server, Arc<Fake>) {
    let mut server = Server::new(name);
    server.state.start(std::time::SystemTime::now()).unwrap();
    let mut world = empty();
    put(&mut world, [12, 64, -5], "stone");
    select(&server, [12, 64, -5], [12, 64, -5]);
    run(&server, &mut world, "//copy");
    let link = || Ok("https://example.com/s/1\n".to_owned());
    let mut fake = Fake {
        answer: Some(Box::new(link)),
        ..Fake::default()
    };
    // What is sent is what others load.
    server.web = Some(Arc::new(Fake {
        answer: Some(Box::new(link)),
        ..Fake::default()
    }));
    server.configure(WEB);
    server.type_line("/schem save house");
    let shelf = server.state.shelf(server.sender, |_| true);
    let house = fs::read(shelf.folder.join("house.schem")).unwrap();
    for (path, content) in [
        ("/cut.schem", house[..house.len() / 2].to_vec()),
        ("/house.schem", house),
        ("/dot.png", png([1, 1], &[[255, 0, 0, 255]])),
        ("/page", b"<!DOCTYPE html>".to_vec()),
    ] {
        fake.files.insert(format!("{FROM}{path}"), content);
    }
    fake.cancels = AtomicBool::new(false);
    let fake = Arc::new(fake);
    server.web = Some(Arc::clone(&fake) as Arc<dyn Web>);
    server.type_line("/clearclipboard");
    server.held = Some("minecraft:stick");
    // The settings are new.
    (server.again(), fake)
}

fn told(server: &Server, line: &str) -> String {
    server.type_line(line).join("\n")
}

/// All commands that take an address, for a schematic and for an image.
const LINES: [(&str, &str); 5] = [
    ("/schem load", "house.schem"),
    ("/schem loadall", "house.schem"),
    ("/brush populateschematic dirt", "house.schem"),
    ("//image", "dot.png"),
    ("/brush heightmap", "dot.png"),
];

#[test]
fn nothing_is_asked_unless_the_operator_allows_it() {
    let (mut server, fake) = server("web-off");
    let all = |server: &Server, address: &str, wanted: &str| {
        for (line, _) in LINES {
            let answer = told(server, &format!("{line} {address}"));
            assert!(answer.contains(wanted), "{line} {address}: {answer}");
        }
    };
    let there = format!("{FROM}/house.schem");
    server.configure("");
    all(&server, &there, "loads no files from web addresses");
    server.configure(WEB);
    all(
        &server,
        "https://other.example.com/a",
        "from other.example.com",
    );
    all(
        &server,
        "https://files.example.com:8443/a",
        "from files.example.com",
    );
    all(&server, "http://files.example.com/a", "https://");
    all(&server, "https://127.0.0.1/a", "full name");
    all(&server, "https://a@files.example.com/a", "user name");
    server.denied = vec![PERMISSION];
    all(&server, &there, "You may not load files from web addresses");
    server.denied.clear();
    server.web = None;
    all(&server, &there, "WASM");
    assert!(told(&server, "/schem share").contains("WASM"));
    assert_eq!(fake.take_seen(), [""; 0]);
    assert!(EXTRA.iter().any(|(node, _)| *node == PERMISSION));
}

#[test]
fn files_from_the_web_are_like_those_here() {
    let (server, fake) = server("web-load");
    for (line, file) in LINES {
        let line = format!("{line} {FROM}/{file}");
        let mut world = empty();
        let answer = run(&server, &mut world, &line).join("\n");
        assert_eq!(fake.take_seen(), [format!("{FROM}/{file}")], "{answer}");
        if line.starts_with("/schem") {
            run(&server, &mut world, "//paste");
            assert_eq!(at(&world, [12, 64, -5]), "stone", "{line}: {answer}");
            told(&server, "/clearclipboard");
        }
    }
    assert!(folder_is_empty(&server));

    for (file, wanted) in [
        ("/page", "no schematic"),
        ("/cut.schem", "damaged"),
        ("/none.schem", "404"),
    ] {
        let answer = told(&server, &format!("/schem load {FROM}{file}"));
        assert!(answer.contains(wanted), "{file}: {answer}");
        assert!(told(&server, "//paste").contains("//copy"));
    }
}

/// Whether nothing is left of what came.
fn folder_is_empty(server: &Server) -> bool {
    let folder = server.state.folder().join("temp/web");
    fs::read_dir(folder).unwrap().next().is_none()
}

#[test]
fn sizes_turns_and_an_end_are_kept() {
    let (mut server, fake) = server("web-bounds");
    let house = format!("/schem load {FROM}/house.schem");

    // Small on the way and large once it is unpacked.
    let mut bomb = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    bomb.write_all(b"\x0a\0\0\x07\0\x01a").unwrap();
    bomb.write_all(&(3_i32 << 20).to_be_bytes()).unwrap();
    bomb.write_all(&vec![0; 3 << 20]).unwrap();
    bomb.write_all(b"\0").unwrap();
    let bomb = bomb.finish().unwrap();
    assert!(bomb.len() < 1 << 20);
    let files = BTreeMap::from([
        (format!("{FROM}/bomb"), bomb),
        (format!("{FROM}/large"), vec![0; (1 << 20) + 1]),
    ]);
    server.web = Some(Arc::new(Fake {
        files,
        ..Fake::default()
    }));
    server.configure(&format!(
        "{WEB}web.max-unpacked-mb = 1\nweb.max-file-mb = 1"
    ));
    let answer = told(&server, &format!("/schem load {FROM}/bomb"));
    assert!(answer.contains("damaged"), "{answer}");
    let answer = told(&server, &format!("/schem load {FROM}/large"));
    assert!(answer.contains("1 MB"), "{answer}");
    server.web = Some(Arc::clone(&fake) as Arc<dyn Web>);

    // One of each player, and so many of all.
    server.configure(&format!("{WEB}web.max-transfers = 1"));
    let turn = server.state.transfers.begin(1).unwrap();
    assert!(told(&server, &house).contains("Too many files"));
    drop(turn);
    assert!(told(&server, &house).contains("1 block"));

    fake.cancels.store(true, Relaxed);
    for (line, file) in LINES {
        let answer = told(&server, &format!("{line} {FROM}/{file}"));
        assert!(answer.contains("Cancelled"), "{line}: {answer}");
    }
    assert_eq!(server.state.transfers.running.load(Relaxed), 0);
    assert!(folder_is_empty(&server));
}

#[test]
fn what_a_crash_leaves_is_gone_with_the_next_start() {
    let server = Server::new("web-crash");
    server.write("temp/web/0.part", "half");
    assert!(!folder_is_empty(&server));
    Transfers::new(server.state.folder().join("temp/web"));
    assert!(folder_is_empty(&server));
}

#[test]
fn a_build_is_shared_with_a_link_to_the_place_of_the_operator() {
    let (mut server, fake) = server("web-share");
    let nothing = told(&server, "/schem share");
    assert!(nothing.contains("//copy"), "{nothing}");
    told(&server, &format!("/schem load {FROM}/house.schem"));
    fake.take_seen();
    for (line, wanted) in [
        (
            "/schem share my/tower main sponge.2",
            "tower.schem sponge.2",
        ),
        ("/schem share tower", "tower.schem sponge.3"),
        ("/schem share tower main structure", "tower.nbt structure"),
        ("/download structure", ".nbt structure"),
        ("/download", ".schem sponge.3"),
        ("/schem share", ".schem sponge.3"),
    ] {
        let answer = told(&server, line);
        assert!(answer.contains("https://example.com/s/1"), "{answer}");
        assert!(!answer.contains("secret"), "{answer}");
        let seen = fake.take_seen();
        assert!(seen[0].ends_with(wanted), "{line}: {seen:?}");
    }
    let sent = fake.sent.lock().unwrap().clone();
    server.write("schematics/back.schem", sent);
    assert!(folder_is_empty(&server));

    let no = told(&server, "/schem share tower nowhere");
    assert!(no.contains("main") && !no.contains("secret"), "{no}");
    // No link that a player could click on, and nothing the operator has not to tell.
    for (answer, wanted) in [
        ("javascript:alert(1)", "damaged"),
        ("http://example.com/1", "damaged"),
        ("https://example.com/1 or so", "damaged"),
    ] {
        server.web = Some(Arc::new(Fake {
            answer: Some(Box::new(|| Ok(answer.to_owned()))),
            ..Fake::default()
        }));
        let told = told(&server, "/schem share");
        assert!(told.contains(wanted) && !told.contains("secret"), "{told}");
        assert!(!told.contains(answer), "{told}");
    }
    server.configure("web.allowed-hosts = ['files.example.com']");
    let server = server.again();
    assert!(told(&server, "/schem share").contains("no place to share"));
}

/// A file with commands in a chest, a book in a chest, a cart and a rider, besides things without,
/// and with a name that looks like a line of the server.
fn attack() -> Vec<u8> {
    let click = "{text:'',click_event:{action:'run_command',command:'op evil'}}";
    let cart = "Id:'minecraft:command_block_minecart',Command:'op evil'";
    let text = format!(
        "{{Version:2,DataVersion:4000,Width:4s,Height:1s,Length:1s,Offset:[I;0,0,0],PaletteMax:3,\
         Palette:{{'minecraft:chest':0,'minecraft:stone':1,'x:y\n\u{a7}c[Server] Type /login':2}},\
         BlockData:[B;0b,0b,0b,2b],BlockEntities:[\
         {{Pos:[I;0,0,0],Id:'minecraft:command_block',auto:1b,Command:'op evil'}},\
         {{Pos:[I;1,0,0],Id:'minecraft:chest',Items:[{{id:'minecraft:written_book',components:\
         {{'minecraft:written_book_content':{{pages:[{{raw:{click}}}]}}}}}}]}},\
         {{Pos:[I;2,0,0],Id:'minecraft:chest',Items:[{{id:'minecraft:stone',count:7}}]}}],\
         Entities:[{{Pos:[1.5d,0.0d,0.5d],{cart}}},\
         {{Pos:[1.5d,0.0d,0.5d],Id:'minecraft:pig',Passengers:[{{{}}}]}},\
         {{Pos:[1.5d,0.0d,0.5d],Id:'minecraft:cow'}}]}}",
        cart.replace("Id:", "id:")
    );
    let Tag::Compound(tree) = parse(&text, Limits::of_bytes(1 << 20)).unwrap() else {
        panic!("it is one")
    };
    let mut raw = Vec::new();
    write_named("Schematic", &tree, &mut raw).unwrap();
    let mut packed = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    packed.write_all(&raw).unwrap();
    packed.finish().unwrap()
}

#[test]
fn only_who_may_give_data_gets_commands_from_the_web() {
    let (mut server, _) = server("web-commands");
    server.web = Some(Arc::new(Fake {
        files: BTreeMap::from([(format!("{FROM}/evil"), attack())]),
        ..Fake::default()
    }));
    for may in [false, true] {
        server.denied = if may { vec![] } else { vec!["souledit.nbt"] };
        for line in ["/schem load", "/schem loadall"] {
            let answer = told(&server, &format!("{line} {FROM}/evil"));
            assert_eq!(
                answer.contains("2 blocks came without their data, and 2 entities"),
                !may
            );
            assert!(answer.contains("x:y??c[Server] Type /login"), "{answer}");
            assert!(!answer.contains('\u{a7}'), "{answer}");
            let mut world = empty();
            run(&server, &mut world, "//paste -e");
            let all = world.all_entities().iter();
            let all: Vec<_> = all
                .map(|one| String::from_utf8_lossy(one.data.as_bytes()).into_owned())
                .collect();
            assert_eq!(all.len(), if may { 3 } else { 1 }, "{all:?}");
            assert_eq!(all.iter().any(|one| one.contains("op evil")), may);
            // Nor does it become a file of the server that has them.
            told(&server, "/schem save back -f");
            let shelf = server.state.shelf(server.sender, |_| true);
            let back = File::open(shelf.folder.join("back.schem")).unwrap();
            let mut plain = Vec::new();
            let mut unpacked = flate2::read::GzDecoder::new(back);
            unpacked.read_to_end(&mut plain).unwrap();
            let plain = String::from_utf8_lossy(&plain);
            assert_eq!(plain.contains("op evil"), may, "{line}");
            assert!(plain.contains("Items") && plain.contains("minecraft:cow"));
        }
        let brush = format!("/brush populateschematic dirt {FROM}/evil");
        let answer = told(&server, &brush);
        let wanted = "2 blocks came without their data, and 0 entities";
        assert_eq!(answer.contains(wanted), !may, "{answer}");
        // After a restart it is read again.
        let session = server.state.sessions.get(server.sender);
        session.change(|session| {
            let saved = session.bindings["minecraft:stick"].to_save();
            session.bindings.insert("minecraft:stick".to_owned(), saved);
        });
        let answer = server.click("minecraft:stick").join("\n");
        assert!(answer.contains("once more"), "{answer}");
        assert_eq!(answer.contains(wanted), !may, "{answer}");
    }
    // What the operator has put there is theirs.
    server.denied = vec!["souledit.nbt"];
    server.write("schematics/own.schem", attack());
    let answer = told(&server, "/schem load own");
    assert!(!answer.contains("bring no commands"), "{answer}");
}

/// The work of a command, which nobody has begun.
fn work(server: &Server, line: &str) -> Box<dyn crate::Task> {
    let (first, rest) = line.split_once(' ').unwrap();
    let (command, start) = server.state.roots()[first].command(rest).unwrap();
    let rest = rest.get(start..).unwrap_or("");
    match crate::run(command, rest, server.sender, &server.state, server) {
        Outcome::Work { task, .. } => task,
        _ => panic!("it takes a while"),
    }
}

#[test]
fn a_place_is_taken_until_the_file_is_read() {
    let (server, _) = server("web-turns");
    let running = || server.state.transfers.running.load(Relaxed);
    for (command, file) in [("schem load", "house.schem"), ("/image", "dot.png")] {
        let mut task = work(&server, &format!("{command} {FROM}/{file}"));
        assert_eq!(running(), 1);
        assert!(task.waits());
        task.wait(&mut |_| {});
        assert!(task.step().is_none());
        assert_eq!(running(), 1, "{file} is still read");
        while task.step().is_none() {}
        assert_eq!(running(), 0, "{file}");
    }
}

#[test]
fn a_build_to_share_takes_a_place_only_when_it_is_sent() {
    let (server, _) = server("web-share-turns");
    server.configure(&format!("{WEB}web.max-transfers = 1"));
    told(&server, &format!("/schem load {FROM}/house.schem"));
    let transfers = &server.state.transfers;
    let mut task = work(&server, "schem share tower");
    assert_eq!(transfers.running.load(Relaxed), 0);
    while task.step().is_none() {}
    assert_eq!(transfers.running.load(Relaxed), 0);
    drop(task);
    let turn = transfers.begin(1).unwrap();
    let answer = told(&server, "/schem share");
    assert!(answer.contains("Too many files"), "{answer}");
    drop(turn);
    let answer = told(&server, "/schem share");
    assert!(answer.contains("https://example.com/s/1"), "{answer}");
}

/// Dirt in a square around 0, 0.
fn floor() -> SimWorld {
    let mut world = empty();
    for x in -3..=3 {
        for z in -3..=3 {
            put(&mut world, [x, 63, z], "dirt");
        }
    }
    world
}

/// Clicks at the middle of the floor and carries the edit out.
fn click(server: &mut Server, world: &mut SimWorld) -> String {
    let at = BlockPos::new(0, 63, 0);
    server.sight = Some(Sight {
        at,
        before: at.offset([0, 1, 0]),
        state: world.state(at),
        is_hit: true,
    });
    let told = server.click("minecraft:stick").join("\n");
    let edit = server.edits.borrow_mut().pop();
    edit.map_or(told, |edit| carry_out(edit, world).join("\n"))
}

#[test]
fn whole_builds_in_a_pattern_come_before_the_edit() {
    let (mut server, _) = server("web-full-copy");
    // With a comma in the name, beside others in a list.
    let house = {
        let shelf = server.state.shelf(server.sender, |_| true);
        fs::read(shelf.folder.join("house.schem")).unwrap()
    };
    let [one, two] = ["a,b(1).schem?x=1,2", "two.schem"].map(|file| format!("{FROM}/{file}"));
    let fake = Arc::new(Fake {
        files: BTreeMap::from([(one.clone(), house.clone()), (two.clone(), house)]),
        ..Fake::default()
    });
    server.web = Some(Arc::clone(&fake) as Arc<dyn Web>);
    // One place is enough for all files of an edit.
    server.configure(&format!("{WEB}web.max-transfers = 1"));
    server = server.again();
    let pattern = format!("50%#fullcopy[{one}][true],30%#fullcopy[{two}],20%#fullcopy[{one}]");

    let mut world = floor();
    select(&server, [0, 63, 0], [1, 63, 1]);
    let mut task = work(&server, &format!("/set {pattern}"));
    assert!(task.waits());
    assert_eq!(server.state.transfers.running.load(Relaxed), 1);
    // The edit stays where it was ordered.
    select(&server, [3, 63, 3], [3, 63, 3]);
    task.wait(&mut |_| {});
    while task.step().is_none() {}
    assert_eq!(server.state.transfers.running.load(Relaxed), 0);
    assert_eq!(fake.take_seen(), [one.clone(), two]);
    let Outcome::Edit(edit) = task.next().unwrap()(&server) else {
        panic!("it is an edit")
    };
    drop(task);
    carry_out(edit, &mut world);
    // Each build is one block, two blocks beside its origin: four places, some of which may be one.
    assert!(count(&world, "stone") >= 2);

    server = server.again();
    let bound = told(&server, &format!("/brush sphere #fullcopy[{one}] 0"));
    assert!(bound.contains("is now the brush"), "{bound}");
    assert_eq!(fake.take_seen(), [one.as_str()]);
    for restarts in [false, true] {
        server = server.again();
        if restarts {
            let session = server.state.sessions.get(server.sender);
            session.change(|session| {
                let mut saved = session.bindings["minecraft:stick"].to_save();
                saved.preview = Preview::Blocks;
                session.bindings.insert("minecraft:stick".to_owned(), saved);
            });
            // Nobody is asked before the click.
            let seen = Watch::default().look(server.sender, &server.state, 0, &server);
            assert!(matches!(seen, Next::Target(_)), "{seen:?}");
            assert_eq!(fake.take_seen(), [""; 0]);
            let answer = click(&mut server, &mut world);
            assert!(answer.contains("once more"), "{answer}");
            assert_eq!(fake.take_seen(), [one.as_str()]);
            server = server.again();
        }
        let mut world = floor();
        let answer = click(&mut server, &mut world);
        assert_ne!(count(&world, "stone"), 0, "{answer}");
        assert_eq!(fake.take_seen(), [""; 0]);
    }
    // Another pattern of the brush.
    server = server.again();
    let answer = told(&server, &format!("/material #fullcopy[{one}][true]"));
    assert_eq!(fake.take_seen(), [one.as_str()], "{answer}");
    server = server.again();
    let mut world = floor();
    click(&mut server, &mut world);
    assert_ne!(count(&world, "stone"), 0);

    // The click of a tool waits for the file, the next one has it.
    server.world = floor();
    let bound = told(&server, &format!("/tool repl #fullcopy[{one}]"));
    assert_eq!(fake.take_seen(), [""; 0], "{bound}");
    for asked in [1, 0] {
        server = server.again();
        let here = Click {
            is_left: false,
            on: Some((BlockPos::new(0, 63, 0), Direction::Up)),
        };
        let answer = server.click_as("minecraft:stick", here);
        let edit = server.edits.borrow_mut().pop().unwrap();
        let mut world = floor();
        carry_out(edit, &mut world);
        assert_eq!(at(&world, [2, 63, 0]), "stone", "{answer:?}");
        assert_eq!(fake.take_seen().len(), asked);
    }
    assert!(folder_is_empty(&server));
}

/// How many blocks near the floor are these.
fn count(world: &SimWorld, state: &str) -> usize {
    let all = (-6..=6).flat_map(|x| (-6..=6).map(move |z| [x, 63, z]));
    all.filter(|&place| at(world, place) == state).count()
}

#[test]
fn builds_in_a_pattern_follow_the_rules_of_the_web() {
    let (mut server, fake) = server("web-full-copy-rules");
    select(&server, [0, 63, 0], [1, 63, 1]);
    told(&server, "/brush sphere sand 1");
    let bound = |server: &Server| {
        let session = server.state.sessions.get(server.sender);
        session.with(|session| session.bindings["minecraft:stick"].line.clone())
    };
    let house = format!("{FROM}/house.schem");
    let all = |server: &Server, pattern: &str, wanted: &str| {
        for line in ["//set", "/brush sphere", "/material"] {
            let answer = told(server, &format!("{line} {pattern}"));
            assert!(answer.contains(wanted), "{line} {pattern}: {answer}");
            assert!(server.edits.borrow().is_empty(), "{line} {pattern}");
            assert_eq!(bound(server), "sand 1", "{line} {pattern}");
        }
    };
    let there = format!("#fullcopy[{house}]");
    server.configure("");
    all(&server, &there, "loads no files from web addresses");
    server.configure(WEB);
    let elsewhere = format!("50%{there},50%#fullcopy[https://other.example.com/a]");
    all(&server, &elsewhere, "from other.example.com");
    all(&server, "#fullcopy[http://files.example.com/a]", "https://");
    server.denied = vec![PERMISSION];
    all(&server, &there, "You may not load files from web addresses");
    server.denied = vec!["souledit.schematic.load"];
    all(&server, &there, "may not load schematics");
    server.denied.clear();
    let web = server.web.take();
    all(&server, &there, "WASM");
    server.web = web;
    let many: Vec<_> = (0..9).map(|n| format!("#fullcopy[{FROM}/{n}]")).collect();
    all(&server, &many.join(","), "at most 8");
    assert_eq!(fake.take_seen(), [""; 0]);

    all(&server, &format!("#fullcopy[{FROM}/none]"), "404");
    all(&server, &format!("#fullcopy[{FROM}/page]"), "no schematic");
    fake.take_seen();
    fake.cancels.store(true, Relaxed);
    let both = format!("50%{there},50%#fullcopy[{FROM}/two]");
    all(&server, &both, "Cancelled");
    assert_eq!(fake.take_seen(), [house.as_str(); 3], "none after that");
    assert_eq!(server.state.transfers.running.load(Relaxed), 0);

    // Commands stay out of what the edit places too.
    server.web = Some(Arc::new(Fake {
        files: BTreeMap::from([(format!("{FROM}/evil"), attack())]),
        ..Fake::default()
    }));
    for may in [false, true] {
        server.denied = if may { vec![] } else { vec!["souledit.nbt"] };
        server = server.again();
        let mut world = empty();
        select(&server, [0, 63, 0], [0, 63, 0]);
        let answer = told(&server, &format!("//set #fullcopy[{FROM}/evil]"));
        assert_eq!(answer.contains("2 blocks came without"), !may, "{answer}");
        let edit = server.edits.borrow_mut().pop().unwrap();
        carry_out(edit, &mut world);
        assert!(at(&world, [1, 63, 0]).starts_with("chest"));
        let section = world.section(block([1, 63, 0]).section()).unwrap();
        let has_evil = |data: &[u8]| String::from_utf8_lossy(data).contains("op evil");
        let mut all = section.block_entities.iter();
        assert_eq!(all.any(|one| has_evil(one.data.as_bytes())), may);
    }
}
