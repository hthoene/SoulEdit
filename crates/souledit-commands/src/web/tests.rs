//! The commands that take web addresses, with a web that does what a test wants.

use std::collections::BTreeMap;
use std::io::{Read as _, Write as _};
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;

use souledit_core::sim::png;

use super::*;
use crate::permissions::EXTRA;
use crate::testing::Server;
use crate::testing::world::{at, empty, put, run, select};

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
