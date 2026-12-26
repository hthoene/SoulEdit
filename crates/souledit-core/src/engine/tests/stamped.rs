//! Whole builds in place of blocks.

use super::*;
use crate::clipboard::{Clipboard, ContentBuilder, Filter, HeldClipboard, Room};
use crate::common::context::Context;
use crate::common::shared::Message;
use crate::common::state::{Axis, Turn};
use crate::engine::{Rehearsal, Rehearsed};
use crate::op::{Stamp, StampError, Stamper};
use crate::parse::ParseErrorKind;

/// Where the pattern is put: over the edges of several chunks.
const MIN: [i32; 3] = [-9, 9, -21];
const MAX: [i32; 3] = [28, 30, 19];
/// The build, and the block that lies at a place: not in its middle, and outside of it along x.
const BUILD: ([i32; 3], [i32; 3]) = ([100, 40, 100], [108, 46, 103]);
const ORIGIN: BlockPos = BlockPos::new(98, 42, 101);

/// Some blocks, among them chests with data, with air and with nothing between them.
fn build() -> (SimWorld, HeldClipboard) {
    let bounds = area(BUILD.0, BUILD.1);
    let mut world = SimWorld::new(HEIGHTS, id("air"), SimClock::default());
    let mut rng = Rng::new(4);
    let kinds = [
        "air",
        "glass",
        "oak_stairs[facing=east]",
        "chest[facing=south]",
    ]
    .map(id);
    for (number, at) in (0..).zip(blocks(bounds)) {
        let state = kinds[rng.below(4) as usize];
        world.set_state(at, state);
        if state == kinds[3] {
            let data = Compound::from_iter([(Box::from("Items"), Tag::Int(number))]);
            let data = EncodedCompound::new(&data).unwrap();
            let block = at.index();
            world.set_block_entity(at, BlockEntity { block, data });
        }
    }
    let clipboard = Clipboard::new(bounds, ORIGIN);
    let mut content =
        ContentBuilder::new(&bounds, Room::of(Arc::new(Memory::new(1 << 20)))).unwrap();
    for chunk in bounds.chunks() {
        for y in bounds.section_heights() {
            let at = chunk.section(y);
            let mut section = world.section(at).unwrap().clone();
            let mut outside = BlockSet::from_box(at, &bounds);
            outside.invert();
            section.leave_out(&outside);
            let entities = std::mem::take(&mut section.block_entities);
            content
                .put(at, &mut section.blocks, entities, None)
                .unwrap();
        }
    }
    clipboard.fill(content.finish(Vec::new()));
    (world, HeldClipboard::new(Arc::new(clipboard)))
}

fn context(build: &HeldClipboard) -> Context {
    let mut context = landscape(3).1;
    context.area = area(MIN, MAX);
    let tile = build.tile(&context.states, Filter::default());
    context.captured.clipboard = Some(Arc::from(tile));
    context
}

/// Replaces dirt with a pattern whose stamps are all this build.
fn replace(pattern: &str, context: &Context) -> Fill {
    Fill {
        shape: Arc::new(area(MIN, MAX)),
        mask: Some(crate::mask::parse("dirt", context).unwrap()),
        pattern: pattern::parse(pattern, context).unwrap(),
        shared: Arc::clone(&context.shared),
    }
}

fn stamper(stamps: Vec<Stamp>, build: &HeldClipboard, most: u64, context: &Context) -> Stamper {
    let stamps: Vec<_> = stamps
        .into_iter()
        .map(|stamp| (stamp, Arc::from([build.clone()])))
        .collect();
    let limits = (128, (most, Message::text("too many")));
    let shared = Arc::clone(&context.shared);
    Stamper::new(&stamps, limits, &context.states, shared).unwrap()
}

fn operation(pattern: &str, most: u64) -> Operation {
    let build = build().1;
    let context = context(&build);
    let fill = replace(pattern, &context);
    let stamper = stamper(context.take_stamps(), &build, most, &context);
    Operation::Block(Box::new(fill)).stamped(stamper, &(0..=63))
}

/// A world of stone with dirt at one of so many blocks.
fn world<const SMALL: bool>(workers: usize, one_of: u32) -> Simulation<SMALL> {
    let mut sim = Simulation::<SMALL>::new(workers, 5);
    let mut rng = Rng::new(9);
    for at in blocks(area(MIN, MAX).grown(3)) {
        if rng.below(one_of) == 0 {
            sim.world.set_state(at, id("dirt"));
        }
    }
    sim
}

fn edited<const SMALL: bool>(workers: usize, one_of: u32, pattern: &str) -> SimWorld {
    let mut sim = world::<SMALL>(workers, one_of);
    sim.submit(1, Urgency::Bulk, operation(pattern, u64::MAX));
    assert_eq!(sim.finish()[0].summary.end, End::Done);
    sim.world
}

fn data(world: &SimWorld, at: BlockPos) -> Option<EncodedCompound> {
    let entities = &world.section(at.section()).unwrap().block_entities;
    let own = entities.iter().find(|entity| entity.block == at.index());
    own.map(|entity| entity.data.clone())
}

fn around() -> BlockBox {
    area([-40, 0, -50], [60, 63, 50])
}

#[track_caller]
fn same(one: &SimWorld, two: &SimWorld) {
    for at in blocks(around()) {
        assert_eq!(one.state(at), two.state(at), "{at:?}");
        assert_eq!(data(one, at), data(two, at), "{at:?}");
    }
}

#[test]
fn builds_lie_on_each_other_in_the_order_of_their_places() {
    let (built, held) = build();
    let pattern = "60%#fullcopy,40%sand";
    for one_of in [2, 40] {
        let old = world::<false>(1, one_of).world;
        // What the pattern leaves at each place.
        let context = context(&held);
        let fill = replace(pattern, &context);
        let mut places = Vec::new();
        for chunk in area(MIN, MAX).chunks() {
            for y in area(MIN, MAX).section_heights() {
                let at = chunk.section(y);
                let mut new = SectionContent::keep(y);
                fill.compute(at, &old, &mut new);
                let set = new.blocks.blocks_where(|state| state != StateId::KEEP);
                places.extend(
                    set.iter()
                        .map(|block| (at.block(block), new.blocks.get(block))),
                );
            }
        }
        places.sort_by_key(|(at, _)| (at.x, at.z, at.y));
        let mut expected = old.clone();
        for (place, state) in places {
            if state.as_stamp().is_none() {
                expected.set_state(place, state);
                continue;
            }
            for from in blocks(area(BUILD.0, BUILD.1)) {
                let state = built.state(from).unwrap();
                let by = [from.x - ORIGIN.x, from.y - ORIGIN.y, from.z - ORIGIN.z];
                let to = place.offset(by);
                if state == id("air") || !HEIGHTS.contains(&to.section().y) {
                    continue;
                }
                expected.set_state(to, state);
                if let Some(data) = data(&built, from) {
                    let block = to.index();
                    expected.set_block_entity(to, BlockEntity { block, data });
                }
            }
        }
        for workers in [1, 8] {
            same(&edited::<false>(workers, one_of, pattern), &expected);
        }
        same(&edited::<true>(1, one_of, pattern), &expected);
    }
}

#[test]
fn turns_and_mirrors_depend_only_on_seed_and_place() {
    for pattern in [
        "#fullcopy[#copy][true]",
        "#fullcopy[#clipboard][false][true]",
        "#mask[=y<20][#fullcopy[#copy][true][true]][5%#fullcopy,glass]",
    ] {
        let one = edited::<false>(1, 60, pattern);
        same(&edited::<false>(8, 60, pattern), &one);
        same(&edited::<true>(1, 60, pattern), &one);
        let all = || blocks(around()).filter_map(|at| one.state(at));
        for facing in ["east", "west"] {
            let stairs = id(&format!("oak_stairs[facing={facing}]"));
            assert!(all().any(|state| state == stairs), "{pattern} {facing}");
        }
        let across = id("oak_stairs[facing=north]");
        let is_turned = pattern.contains("[true]]") || pattern.ends_with("[#copy][true]");
        assert_eq!(all().any(|state| state == across), is_turned, "{pattern}");
    }
}

#[test]
fn limits_and_protection_count_every_block_of_a_build() {
    let place = area([4, 20, 3], [4, 20, 3]);
    let run = |limit: Option<u64>, allowed: Option<Box<dyn Allowed>>| {
        let held = build().1;
        let context = context(&held);
        let fill = Fill {
            shape: Arc::new(place),
            mask: None,
            pattern: pattern::parse("#fullcopy", &context).unwrap(),
            shared: Arc::clone(&context.shared),
        };
        let stamper = stamper(context.take_stamps(), &held, u64::MAX, &context);
        let mut sim = Sim::new(2, 1);
        sim.engine.submit(Edit {
            session: SessionId(1),
            urgency: Urgency::Bulk,
            operation: Operation::Block(Box::new(fill)).stamped(stamper, &(0..=63)),
            entities: None,
            payment: None,
            limit,
            generate: true,
            allowed,
            forbidden: None,
            breaker: None,
            recorder: None,
            updates: None,
        });
        (sim.finish().remove(0).summary, sim.world)
    };
    let (all, whole) = run(None, None);
    assert_eq!(all.end, End::Done);
    let built = build().0;
    let parts = blocks(area(BUILD.0, BUILD.1));
    let parts = parts
        .filter(|&at| built.state(at) != Some(id("air")))
        .count();
    assert_eq!(all.changed, parts as u64);
    let some = run(Some(10), None).0;
    assert_eq!((some.end, some.changed), (End::LimitReached, 10));
    // The place itself is allowed, a part of what is placed there is not.
    let allowed = area([0, 0, 0], [9, 21, 30]);
    let (part, world) = run(None, Some(Box::new(Inside(allowed))));
    assert_eq!(part.changed + part.left_out, parts as u64);
    assert!(part.changed > 0 && part.left_out > 0);
    let old = Sim::new(1, 1).world;
    for at in blocks(around()) {
        let from = if allowed.contains(at) { &whole } else { &old };
        assert_eq!(world.state(at), from.state(at), "{at:?}");
    }
}

#[test]
fn too_many_and_too_large_builds_are_refused() {
    let held = build().1;
    let volume = area(BUILD.0, BUILD.1).volume();
    let dirt = {
        let world = world::<false>(1, 40).world;
        let places = blocks(area(MIN, MAX));
        places
            .filter(|&at| world.state(at) == Some(id("dirt")))
            .count() as u64
    };
    for (most, is_enough) in [(dirt * volume, true), (dirt * volume - 1, false)] {
        let mut sim = world::<false>(4, 40);
        sim.submit(1, Urgency::Bulk, operation("#fullcopy", most));
        let end = sim.finish().remove(0).summary.end;
        let failure = Failure::Builds(Box::new(Message::text("too many")));
        assert_eq!(
            end,
            if is_enough {
                End::Done
            } else {
                End::Failed(failure)
            }
        );
    }
    let context = context(&held);
    pattern::parse("#fullcopy[#copy][true]", &context).unwrap();
    let stamps = context.take_stamps();
    let attempt = |held: &HeldClipboard, longest| {
        let stamps: Vec<_> = stamps
            .iter()
            .map(|s| (s.clone(), Arc::from([held.clone()])))
            .collect();
        let limits = (longest, (9, Message::text("")));
        Stamper::new(&stamps, limits, &context.states, Arc::default()).err()
    };
    assert_eq!(attempt(&held, 9), None);
    assert_eq!(attempt(&held, 8), Some(StampError::TooLarge(8)));
    let far = Clipboard::new(area([0; 3], [3; 3]), BlockPos::new(130, 0, 0));
    let far = HeldClipboard::new(Arc::new(far)).turned(Turn::around(Axis::Y, 1));
    assert_eq!(attempt(&far, 128), Some(StampError::TooFar));
}

#[test]
fn builds_stand_only_where_the_pattern_itself_is_asked() {
    let held = build().1;
    let mut context = context(&held);
    let wrong = |text: &str, context: &Context| pattern::parse(text, context).unwrap_err().kind;
    for inside in [
        "#offset[0][1][0][#fullcopy]",
        "#spread[1][1][1][stone,#mask[stone][#fullcopy][dirt]]",
        "#solidspread[1][1][1][#fullcopy]",
        "#surfacespread[2][#fullcopy]",
    ] {
        assert_eq!(
            wrong(inside, &context),
            ParseErrorKind::NoBuildsInside,
            "{inside}"
        );
    }
    let by = crate::transform::parse("#pattern[#fullcopy]", &context);
    assert_eq!(by.unwrap_err().kind, ParseErrorKind::NoBuildsInside);
    assert_eq!(
        wrong("#fullcopy[a][maybe]", &context),
        ParseErrorKind::NoSwitch
    );
    assert_eq!(wrong("#fullcopy[]", &context), ParseErrorKind::NoName);
    for right in [
        "#all[stone][#fullcopy]",
        "#linear[#fullcopy,stone]",
        "#!y[#fullcopy[a/b c.schem]]",
    ] {
        assert!(pattern::parse(right, &context).is_ok(), "{right}");
    }
    let names = context.take_stamps();
    let names: Vec<_> = names
        .iter()
        .map(|s| s.from.as_ref().map(|n| n.name.as_str()))
        .collect();
    assert_eq!(names, [None, None, Some("a/b c.schem")]);
    context.captured.clipboard = None;
    assert_eq!(wrong("#fullcopy", &context), ParseErrorKind::NoClipboard);
    assert!(pattern::parse("#fullcopy[a]", &context).is_ok());
    context.stamps = None;
    assert_eq!(
        wrong("#fullcopy[a]", &context),
        ParseErrorKind::NoBuildsHere
    );
}

#[test]
fn a_rehearsal_finds_the_blocks_of_builds_or_the_box_around_them() {
    let late = || {
        let build = build().1;
        let context = context(&build);
        let fill = replace("#fullcopy", &context);
        let mut stamper = Some(stamper(context.take_stamps(), &build, u64::MAX, &context));
        let farthest = area(MIN, MAX).grown(128);
        Operation::Block(Box::new(fill)).stamped_once_read(
            Box::new(move || Ok(stamper.take())),
            (farthest, 0..=63),
            Arc::clone(&context.shared),
        )
    };
    let mut sim = world::<false>(4, 40);
    let before = sim.world.clone();
    let mut rehearsed = |most| {
        let edit = Edit {
            session: SessionId(1),
            urgency: Urgency::Interactive,
            operation: late(),
            entities: None,
            limit: None,
            generate: false,
            allowed: None,
            forbidden: None,
            breaker: None,
            payment: None,
            recorder: None,
            updates: None,
        };
        let heard = Arc::new(Mutex::new(None));
        let tell = Arc::clone(&heard);
        let rehearsal = Rehearsal::new(most, move |found| *tell.lock().unwrap() = Some(found));
        sim.engine.rehearse(edit, rehearsal);
        sim.finish();
        heard.lock().unwrap().take().unwrap()
    };
    // Not the box in which it looks for them before they are read.
    let bounds = operation("#fullcopy", u64::MAX).bounds();
    assert_eq!(rehearsed(100), Rehearsed::TooMany(bounds));
    let Rehearsed::Blocks(found) = rehearsed(1_000_000) else {
        panic!("it fits");
    };
    let after = edited::<false>(4, 40, "#fullcopy");
    let changed = |&at: &BlockPos| before.state(at) != after.state(at);
    let expected: std::collections::HashSet<_> = blocks(around()).filter(changed).collect();
    assert_eq!(found.len(), expected.len());
    assert!(found.iter().all(|at| expected.contains(at)));
}
