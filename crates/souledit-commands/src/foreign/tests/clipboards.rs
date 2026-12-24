//! Clipboards of plugins: made, copied, loaded, pasted and handed over.

use std::fs;
use std::path::{Path, PathBuf};

use souledit_core::common::nbt::{Compound, EncodedCompound, Tag};
use souledit_core::common::pos::SectionPos;
use souledit_core::common::section::BlockEntity;
use souledit_core::common::state::Axis;
use souledit_core::foreign::Filled;

use super::*;

/// A section all of one block.
fn full(name: &str) -> Filled {
    let state = tables().states.parse(name).unwrap();
    Filled {
        palette: vec![state.get().into()],
        blocks: Vec::new(),
    }
}

fn pasting(id: u128, clipboard: &str, at: [i32; 3]) -> EditRequest {
    let step = Step::Paste(Pasting {
        clipboard: clipboard.to_owned(),
        world: WORLD.to_owned(),
        at: block(at),
        flip: None,
        turn: 0.0,
        air: true,
        entities: false,
        biomes: false,
        mask: None,
    });
    EditRequest { step, ..small(id) }
}

fn turned(request: EditRequest, flip: Option<Axis>, turn: f64) -> EditRequest {
    let Step::Paste(pasting) = request.step else {
        panic!("no paste");
    };
    let step = Step::Paste(Pasting {
        flip,
        turn,
        ..pasting
    });
    EditRequest { step, ..request }
}

fn copying(name: &str, area: [[i32; 3]; 2]) -> CopyRequest {
    CopyRequest {
        name: name.to_owned(),
        world: WORLD.to_owned(),
        area: Area::Cuboid(area.map(block)),
        origin: None,
        mask: None,
        entities: false,
        biomes: false,
    }
}

fn chest(at: [i32; 3], number: i32) -> BlockEntity {
    let data = Compound::from_iter([(Box::from("Items"), Tag::Int(number))]);
    BlockEntity {
        block: block(at).index(),
        data: EncodedCompound::new(&data).unwrap(),
    }
}

impl Running {
    fn put_chest(&mut self, at: [i32; 3], number: i32) {
        let state = tables().states.parse("chest").unwrap();
        self.world.set_state(block(at), state);
        self.world.set_block_entity(block(at), chest(at, number));
    }

    /// What lies in a chest.
    fn in_chest(&self, at: [i32; 3]) -> Option<EncodedCompound> {
        let entities = &self.world.section(block(at).section())?.block_entities;
        let found = entities.iter().find(|e| e.block == block(at).index());
        found.map(|entity| entity.data.clone())
    }

    fn fill(&self, name: &str, size: [u32; 3], sections: &[([i32; 3], &str)]) {
        self.around(|around| {
            let origin = BlockPos::new(0, 0, 0);
            (around.make(&self.plugin, name.to_owned(), (size, origin))).unwrap();
            for ([x, y, z], state) in sections {
                let section = (SectionPos::new(*x, *y, *z), full(state));
                around.put(&self.plugin, name, vec![section]).unwrap();
            }
        });
    }

    fn copy(&mut self, id: u128, request: CopyRequest) {
        let made = self.around(|around| around.copy(&self.plugin, request));
        let (edit, copying) = made.unwrap();
        self.copying.insert(id, copying);
        let order = Order {
            id,
            kind: Kind::Copy,
            player: None,
            keeper: Keeper::Nobody,
            touched: Some(Touched::by(&edit.edit.world, &edit.edit.operation)),
        };
        self.enter(order, Work::Edit(Box::new(edit))).unwrap();
    }

    fn names(&self) -> Vec<String> {
        let all = self.clipboards.list(&self.plugin).into_iter();
        all.map(|about| about.name).collect()
    }

    /// Does the work on a file and keeps what was loaded.
    fn work(&self, mut work: FileWork) -> Result<Found, String> {
        loop {
            match work.step() {
                None => {}
                Some(Filed::Done(found, held)) => {
                    if let Some((name, held)) = held {
                        self.clipboards.keep(&self.plugin, name, held, 0);
                    }
                    return Ok(found);
                }
                Some(Filed::Failed(why)) => return Err(english(&why)),
                Some(Filed::Cancelled) => return Err("cancelled".to_owned()),
            }
        }
    }

    fn loading(&self, source: Source) -> Result<FileWork, Refused> {
        let home = self.home();
        let name = "loaded".to_owned();
        self.around(|around| around.load(&self.plugin, name, source, Some(&home)))
    }

    fn load(&self, file: &str) -> Result<Found, String> {
        self.work(self.loading(Source::File(file.to_owned())).unwrap())
    }

    fn saving(&self, file: &str, overwrite: bool) -> Result<FileWork, Refused> {
        let request = SaveRequest {
            name: "house".to_owned(),
            file: file.to_owned(),
            format: None,
            overwrite,
        };
        let home = self.home();
        self.around(|around| around.save(&self.plugin, request, Some(&home)))
    }

    fn save(&self, file: &str) -> Result<Found, String> {
        self.work(self.saving(file, false).unwrap())
    }

    fn folder(&self) -> PathBuf {
        let sessions = self.server.state.sessions.folder();
        sessions.parent().unwrap().to_owned()
    }

    /// The folder of the plugin itself.
    fn home(&self) -> PathBuf {
        home_of(&self.folder().join("plugins"), &self.plugin).unwrap()
    }

    fn schematic(&self, name: &str) -> PathBuf {
        self.folder().join("schematics").join(name)
    }
}

#[test]
fn a_made_clipboard_is_pasted_turned_and_leaves_what_nobody_has_filled() {
    let mut sim = Running::new("foreign-made");
    // The last one first, and the one between them never.
    sim.fill(
        "house",
        [40, 3, 2],
        &[
            ([2, 0, 0], "sand"),
            ([0, 0, 0], "stone"),
            ([0, 0, 0], "dirt"),
        ],
    );
    let about = sim.clipboards.list(&sim.plugin).pop().unwrap();
    assert!(about.is_open && about.size == [40, 3, 2]);
    sim.run(pasting(1, "house", [100, 0, 100]));
    assert!(sim.is_all([[100, 0, 100], [115, 2, 101]], "dirt"));
    assert!(sim.is_all([[116, 0, 100], [131, 2, 101]], "stone"));
    assert!(sim.is_all([[132, 0, 100], [139, 2, 101]], "sand"));
    assert!(sim.is_all([[140, 0, 100], [150, 9, 110]], "stone"));

    // Nothing more goes in now.
    let put = vec![(SectionPos::new(0, 0, 0), full("dirt"))];
    let closed = sim.around(|around| around.put(&sim.plugin, "house", put));
    assert_eq!(closed, Err(Refused::Closed));

    // As //rotate 90: what went east goes south. Mirrored before, it goes north.
    sim.run(turned(pasting(2, "house", [0, 50, 0]), None, 90.0));
    assert!(sim.is_all([[-1, 50, 0], [0, 52, 15]], "dirt"));
    assert!(sim.is_all([[-1, 50, 32], [0, 52, 39]], "sand"));
    let mirrored = turned(pasting(3, "house", [0, 80, 0]), Some(Axis::X), 90.0);
    sim.run(mirrored);
    assert!(sim.is_all([[-1, 80, -39], [0, 82, -32]], "sand"));
    // An angle between is none that is refused.
    let ended = sim.run(turned(pasting(4, "house", [0, 120, 0]), None, 30.0));
    assert!(ended.end == Ending::Done && ended.changed > 100);
    assert_eq!(sim.undo(5, 1).changed, 16 * 3 * 2 + 8 * 3 * 2);
    assert!(sim.is_all([[100, 0, 100], [139, 2, 101]], "stone"));

    // In texts it is #clipboard.
    let mut request = set(6, [[0, 200, 0], [15, 202, 1]], "#clipboard");
    let nothing = sim.make(request.clone()).unwrap_err();
    assert!(matches!(nothing, Refused::Unreadable { .. }));
    if let Step::Set { clipboard, .. } = &mut request.step {
        *clipboard = Some("house".to_owned());
    }
    assert_eq!(sim.run(request).changed, 16 * 3 * 2);
}

#[test]
fn what_is_read_can_be_put_in_again() {
    let mut sim = Running::new("foreign-read");
    sim.run(set(1, [[0, 0, 0], [40, 20, 40]], "dirt,sand,oak_log"));
    sim.copy(2, copying("one", [[3, 2, 1], [38, 19, 30]]));
    sim.finish();
    assert_eq!(sim.names(), ["one"]);
    let (mut after, mut calls, mut all) = (0, 0, Vec::new());
    loop {
        let read = |around: &Around<'_>| around.read(&sim.plugin, "one", (after, 60_000));
        let part = sim.around(read).unwrap();
        assert!(!part.sections.is_empty() && part.sections.len() < 10);
        all.extend(part.sections);
        calls += 1;
        match part.next {
            Some(next) => after = next,
            None => break,
        }
    }
    assert_eq!((all.len(), calls), (3 * 2 * 2, 2));
    all.reverse();
    let size = [36, 18, 30];
    sim.around(|around| {
        let place = (size, BlockPos::new(0, 0, 0));
        around.make(&sim.plugin, "two".to_owned(), place).unwrap();
        around.put(&sim.plugin, "two", all).unwrap();
    });
    sim.run(pasting(3, "two", [100, 0, 100]));
    let pasted = sim.blocks([[100, 0, 100], [135, 17, 129]]);
    assert_eq!(pasted, sim.blocks([[3, 2, 1], [38, 19, 30]]));
}

#[test]
fn no_chest_is_copied_or_lost_when_a_plugin_pastes_over_it() {
    let mut sim = Running::new("foreign-chests");
    let (from, over, beside) = ([5, 5, 5], [55, 5, 5], [57, 5, 5]);
    sim.put_chest(from, 1);
    sim.put_chest(over, 2);
    sim.put_chest(beside, 3);
    let before = [from, over, beside].map(|at| sim.in_chest(at));
    sim.copy(1, copying("one", [[4, 4, 4], [6, 6, 6]]));
    // What comes after the copy is not in it.
    sim.start(set(2, [[4, 4, 4], [6, 6, 6]], "air")).unwrap();
    sim.start(set(3, SMALL, "sand")).unwrap();
    sim.finish();
    assert_eq!(sim.in_chest(from), None);

    sim.run(pasting(4, "one", [54, 4, 4]));
    assert_eq!(sim.in_chest(over), before[0]);
    assert_eq!(sim.in_chest(beside), before[2]);
    // One that a plugin puts there is empty, also where the same one stood.
    let mut blocks = vec![KEEP_BYTES; 4096];
    blocks[block(over).index().get()] = [0, 0];
    let section = Filled {
        blocks: blocks.concat(),
        ..full("chest")
    };
    let step = Step::Blocks {
        world: WORLD.to_owned(),
        sections: vec![(block(over).section(), section)],
    };
    let ended = sim.run(EditRequest { step, ..small(5) });
    assert_eq!((ended.end, ended.changed), (Ending::Done, 1));
    assert!(
        sim.in_chest(over)
            .is_none_or(|data| data != before[0].clone().unwrap())
    );
    assert_eq!(sim.in_chest(beside), before[2]);
    for (id, edit) in [(10, 5), (11, 4), (12, 3), (13, 2)] {
        assert_eq!(sim.undo(id, edit).end, Ending::Done);
        if edit == 5 {
            assert_eq!(sim.in_chest(over), before[0]);
        }
    }
    let after = [from, over, beside].map(|at| sim.in_chest(at));
    assert_eq!(after, before);
}

const KEEP_BYTES: [u8; 2] = u16::MAX.to_le_bytes();

#[test]
fn sections_that_are_wrong_are_mistakes_and_change_nothing() {
    let sim = Running::new("foreign-sections");
    let near = SectionPos::new(0, 0, 0);
    let bad = Filled {
        palette: vec![60_000],
        blocks: Vec::new(),
    };
    let short = Filled {
        blocks: vec![0; 100],
        ..full("dirt")
    };
    let many = (0..101).map(|x| (SectionPos::new(x, 0, 0), full("dirt")));
    let world = |sections| Step::Blocks {
        world: WORLD.to_owned(),
        sections,
    };
    for sections in [
        vec![],
        many.collect(),
        vec![(near, bad.clone())],
        vec![(near, short)],
        vec![(near, full("dirt")), (near, full("sand"))],
        vec![(SectionPos::new(i32::MAX, 0, 0), full("dirt"))],
    ] {
        let step = world(sections);
        let refused = sim.make(EditRequest { step, ..small(1) }).unwrap_err();
        assert_eq!(wrong_field(&refused), Some("sections"), "{refused:?}");
    }
    sim.fill("house", [16, 16, 16], &[]);
    let put = |sections| sim.around(|around| around.put(&sim.plugin, "house", sections));
    let outside = SectionPos::new(1, 0, 0);
    for sections in [
        vec![(near, full("dirt")), (outside, full("dirt"))],
        vec![(near, full("dirt")), (near, bad)],
    ] {
        assert_eq!(wrong_field(&put(sections).unwrap_err()), Some("sections"));
    }
    let read = sim.around(|around| around.read(&sim.plugin, "house", (0, 1_000)));
    assert!(read.unwrap().sections.is_empty());
    assert_eq!(
        sim.make(pasting(1, "no", [0, 0, 0])).unwrap_err(),
        Refused::NotFound("clipboard")
    );
    let far = sim.make(pasting(1, "house", [i32::MAX, 0, 0])).unwrap_err();
    assert_eq!(wrong_field(&far), Some("at"));
    let turn = turned(pasting(1, "house", [0, 0, 0]), None, f64::NAN);
    assert_eq!(wrong_field(&sim.make(turn).unwrap_err()), Some("turn"));
}

#[test]
fn clipboards_have_bounds_and_go_when_nobody_uses_them() {
    let mut sim = Running::new("foreign-bounds");
    let make = |sim: &Running, name: &str, size| {
        let place = (size, BlockPos::new(0, 0, 0));
        let made = sim.around(|around| around.make(&sim.plugin, name.to_owned(), place));
        made.map(drop)
    };
    for (name, size, field) in [
        ("", [1, 1, 1], "name"),
        ("a\nb", [1, 1, 1], "name"),
        ("a", [1, 0, 1], "size"),
    ] {
        let refused = make(&sim, name, size).unwrap_err();
        assert_eq!(wrong_field(&refused), Some(field));
    }
    let large = make(&sim, "large", [1_000, 384, 1_000]).unwrap_err();
    assert!(matches!(large, Refused::Limit(_, Some(50_000_000))));
    let list = make(&sim, "list", [u32::MAX; 3]).unwrap_err();
    assert!(matches!(list, Refused::Limit(..)));
    for number in 0..256 {
        make(&sim, &format!("{number}"), [1, 1, 1]).unwrap();
    }
    let more = make(&sim, "more", [1, 1, 1]).unwrap_err();
    assert!(matches!(more, Refused::Limit(_, Some(256))));
    make(&sim, "7", [2, 1, 1]).unwrap();
    // Those of others do not count, and nobody sees them.
    let own = std::mem::replace(&mut sim.plugin, Plugin::new("other"));
    assert_eq!(sim.names(), [""; 0]);
    make(&sim, "more", [1, 1, 1]).unwrap();
    sim.plugin = own;

    sim.now_ms.set(1_000);
    make(&sim, "8", [2, 1, 1]).unwrap();
    assert!(sim.clipboards.sweep(1_000, 1_000));
    assert_eq!(sim.names(), ["8"]);
    sim.clipboards.drop_one(&sim.plugin, "8");
    sim.clipboards.drop_one(&sim.plugin, "8");
    assert!(!sim.clipboards.sweep(1_000, 1_000));
    make(&sim, "9", [2, 1, 1]).unwrap();
    sim.clipboards.forget(&sim.plugin);
    assert_eq!(sim.names(), [""; 0]);
    assert_eq!(sim.server.state.clipboards.used(), 0);
}

#[test]
fn a_player_keeps_what_a_plugin_gives_also_after_a_restart() {
    let mut sim = Running::new("foreign-give");
    let anna = Sender::Player(ANNA);
    sim.fill("kit", [20, 2, 2], &[([0, 0, 0], "sand")]);
    let give = |player| sim.around(|around| around.give(&sim.plugin, "kit", player));
    assert_eq!(give(99), Err(Refused::Offline));
    give(ANNA).unwrap();
    let state = Arc::clone(&sim.server.state);
    while !state.save(SystemTime::now()).unwrap() {}
    // The plugin still has it, and gives it to somebody else.
    let other = state.sessions.join(Sender::Player(2));
    state.load_session(&other, SystemTime::now()).unwrap();
    sim.around(|around| around.give(&sim.plugin, "kit", 2))
        .unwrap();
    while !state.save(SystemTime::now()).unwrap() {}
    sim.restart();
    let state = Arc::clone(&sim.server.state);
    for player in [anna, Sender::Player(2)] {
        let slot = state.sessions.join(player);
        state.load_session(&slot, SystemTime::now()).unwrap();
        let held = slot.with(|session| session.clipboard().cloned()).unwrap();
        assert_eq!(held.clipboard.content().unwrap().blocks(), 16 * 2 * 2);
    }

    // And back, with how the player has turned it.
    sim.clipboards.forget(&sim.plugin);
    let slot = state.sessions.get(anna);
    slot.change(|session| {
        session.turn_clipboards(souledit_core::common::slant::Pose::around(Axis::Y, 90.0))
    });
    let take = |player| {
        let name = "taken".to_owned();
        sim.around(|around| around.take(&sim.plugin, name, player))
    };
    let (about, count) = take(ANNA).unwrap();
    assert_eq!((about.size, count), ([2, 2, 20], 1));
    assert_eq!(about.origin, BlockPos::new(1, 0, 0));
    slot.change(|session| session.set_clipboards(None));
    assert_eq!(take(ANNA).unwrap_err(), Refused::NotFound("clipboard"));
    sim.run(pasting(1, "taken", [0, 0, 0]));
    assert!(sim.is_all([[-1, 0, 0], [0, 1, 15]], "sand"));
}

#[test]
fn no_name_of_a_file_leads_out_of_its_folder() {
    let sim = Running::new("foreign-files");
    sim.fill("house", [3, 3, 3], &[([0, 0, 0], "sand")]);
    let outside = sim.folder().join("outside.schem");
    for name in [
        "../outside",
        "a/../../outside",
        "/etc/passwd",
        &outside.to_string_lossy(),
        "own:../my-arena/a",
        "own:/etc/passwd",
        "own:..",
        "own:own:a",
        "c:\\a",
        "a\\..\\b",
        "",
        "own:",
        ".",
    ] {
        let load = sim.loading(Source::File(name.to_owned())).unwrap_err();
        assert!(matches!(load, Refused::BadFile(_)), "{name}: {load:?}");
        let save = sim.saving(name, true).unwrap_err();
        assert!(matches!(save, Refused::BadFile(_)), "{name}: {save:?}");
    }

    let saved = sim.save("arenas/one").unwrap();
    assert_eq!(saved.file.as_deref(), Some("arenas/one.schem"));
    assert!(sim.schematic("arenas/one.schem").is_file());
    let loaded = sim.load("arenas/one").unwrap();
    assert_eq!(loaded.file, saved.file);
    let about = loaded.clipboard.unwrap();
    assert_eq!((about.size, about.blocks), ([3, 3, 3], 27));
    // An old one is only replaced if the plugin wants that.
    assert!(sim.save("arenas/one").unwrap_err().contains("one.schem"));
    sim.work(sim.saving("arenas/one", true).unwrap()).unwrap();
    assert!(sim.load("arenas/two").unwrap_err().contains("arenas/two"));

    // The folder of the plugin itself, which nobody makes for it.
    assert!(sim.save("own:one").is_err() && !sim.home().exists());
    fs::create_dir_all(sim.home()).unwrap();
    let saved = sim.save("own:one").unwrap();
    assert_eq!(saved.file.as_deref(), Some("own:one.schem"));
    assert_eq!(files(&sim.home()), ["one.schem"]);
    sim.load("own:one").unwrap();
    let nowhere = sim.around(|around| {
        let source = Source::File("own:one".to_owned());
        around.load(&sim.plugin, "a".to_owned(), source, None).err()
    });
    assert_eq!(wrong_field(&nowhere.unwrap()), Some("file"));
    assert_eq!(home_of(Path::new("plugins"), &Plugin::new("../a")), None);
    assert_eq!(home_of(Path::new("plugins"), &Plugin::new("a/b")), None);
}

fn files(folder: &Path) -> Vec<String> {
    let all = fs::read_dir(folder).unwrap().flatten();
    all.map(|entry| entry.file_name().into_string().unwrap())
        .collect()
}

#[cfg(unix)]
#[test]
fn links_of_plugins_are_followed_only_if_the_admin_says_so() {
    use std::os::unix::fs::symlink;

    let sim = Running::new("foreign-links");
    sim.fill("house", [3, 3, 3], &[([0, 0, 0], "sand")]);
    sim.save("one").unwrap();
    fs::create_dir_all(sim.home()).unwrap();
    let outside = sim.folder().join("outside");
    fs::create_dir(&outside).unwrap();
    fs::copy(sim.schematic("one.schem"), outside.join("two.schem")).unwrap();
    symlink(&outside, sim.schematic("way")).unwrap();
    symlink(outside.join("two.schem"), sim.home().join("link.schem")).unwrap();
    for name in ["way/two", "own:link"] {
        assert!(sim.load(name).unwrap_err().contains("is a link"), "{name}");
        let save = sim.work(sim.saving(name, true).unwrap());
        assert!(save.unwrap_err().contains("is a link"), "{name}");
    }
    sim.server.configure("schematics.allow-symlinks = true");
    sim.load("way/two").unwrap();
    sim.load("own:link").unwrap();
}

#[test]
fn a_schematic_in_a_call_has_a_bound() {
    let sim = Running::new("foreign-bytes");
    sim.fill("house", [3, 3, 3], &[([0, 0, 0], "sand")]);
    sim.save("one").unwrap();
    let mut bytes = fs::read(sim.schematic("one.schem")).unwrap();
    // What stands behind the content does not disturb.
    bytes.resize(MOST_BYTES, 0);
    let found = sim.work(sim.loading(Source::Bytes(bytes.clone())).unwrap());
    assert_eq!(found.unwrap().clipboard.unwrap().blocks, 27);
    bytes.push(0);
    let refused = sim.loading(Source::Bytes(bytes)).unwrap_err();
    assert!(matches!(refused, Refused::Limit(_, Some(1_000_000))));
    let junk = sim.work(sim.loading(Source::Bytes(vec![7; 1_000])).unwrap());
    assert_ne!(junk.unwrap_err(), "");
}

#[test]
fn files_come_one_after_the_other_and_hold_up_no_edit() {
    let sim = Running::new("foreign-file-orders");
    sim.fill("house", [3, 3, 3], &[([0, 0, 0], "sand")]);
    let file = |id, kind| Order {
        id,
        kind,
        player: None,
        keeper: Keeper::Nobody,
        touched: None,
    };
    let enter = |order: Order| {
        // Only the turn counts here.
        let work = Work::Edit(Box::new(sim.make(small(0)).unwrap()));
        sim.enter(order, work).unwrap()
    };
    let begun = || -> Vec<_> { sim.inbox.borrow().iter().map(|(_, turn)| turn.id).collect() };
    assert_eq!(enter(file(1, Kind::Save)), Entered::Taken { waits: 0 });
    assert_eq!(enter(file(2, Kind::Load)), Entered::Taken { waits: 1 });
    sim.start(small(3)).unwrap();
    assert_eq!(begun(), [1, 3]);
    let submit = |session, turn| sim.inbox.borrow_mut().push((session, turn));
    let over = (&nothing(End::Done), Ok(Found::default()));
    sim.orders
        .finished(&sim.plugin, 1, over, 0, &submit)
        .unwrap();
    assert_eq!(begun(), [1, 3, 2]);

    // The server's own clipboards wait for nobody either, and a file that is given up is gone.
    let mut work = sim.saving("one", false).unwrap();
    while !sim.schematic("one.schem.part").exists() {
        assert!(work.step().is_none());
    }
    work.cancelling()
        .store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(matches!(work.step(), Some(Filed::Cancelled)));
    assert_eq!(files(&sim.schematic("")), [""; 0]);
    sim.save("one").unwrap();
}
