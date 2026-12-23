//! `//set` and `//replace` up to the edit they ask for.

use souledit_core::common::pos::{BlockIndex, BlockPos, SectionPos};
use souledit_core::common::section::SectionContent;
use souledit_core::op::Operation;
use souledit_core::sim::{SimClock, SimWorld, states};

use crate::limits::UNRESTRICTED;
use crate::testing::Server;

fn select(server: &Server, corners: [Option<[i32; 3]>; 2]) {
    let session = server.state.sessions.get(server.sender);
    session.change(|session| {
        let selection = session.selections.of("minecraft:overworld");
        let [first, second] = corners.map(|corner| corner.map(|[x, y, z]| BlockPos::new(x, y, z)));
        if let Some(at) = first {
            selection.first(at);
        }
        if let Some(at) = second {
            selection.second(at, 20).unwrap();
        }
    });
}

#[test]
fn nothing_happens_without_a_selection_that_may_be_edited() {
    let mut server = Server::new("no-region");
    server.denied.push(UNRESTRICTED);
    let answer = |server: &Server| server.type_line("//set stone").join(" ");
    assert!(answer(&server).contains("//wand"));
    select(&server, [Some([0, 0, 0]), None]);
    assert!(answer(&server).contains("//pos2"));
    select(&server, [Some([0, 0, 0]), Some([999, 99, 999])]);
    assert!(answer(&server).contains("100,000,000"));
    select(&server, [Some([0, 400, 0]), Some([9, 999, 9])]);
    assert!(answer(&server).contains("above or below"));
    select(&server, [Some([0, 0, 0]), Some([30_000_000, 0, 0])]);
    assert!(answer(&server).contains("30,000,000"));
    select(&server, [Some([0, 0, 0]), Some([9, 9, 9])]);
    server.type_line("//world the_nether");
    assert!(answer(&server).contains("//wand"));
    server.type_line("//world");
    server.waiting = 10;
    assert!(answer(&server).contains("//cancel"));
    assert!(server.type_line("//set stoone")[1].contains("stoone"));
    assert!(server.edits.borrow().is_empty());
}

#[test]
fn the_edit_does_what_was_typed() {
    let table = states();
    let state = |name| table.block(table.find(name).unwrap()).default_state();
    let (dirt, air) = (state("dirt"), state("air"));
    let mut world = SimWorld::new(-4..=19, state("stone"), SimClock::default());
    for (x, state) in [(1, dirt), (2, dirt), (3, air)] {
        world.set_state(BlockPos::new(x, 310, 1), state);
    }
    for (line, changed) in [
        ("//set dirt", 180),
        ("//replace dirt", 179),
        ("//replace stone dirt -f", 177),
        ("//re air dirt", 1),
        ("//rep sand dirt", 0),
    ] {
        let server = Server::new("edit");
        select(&server, [Some([1, 300, 1]), Some([3, 330, 3])]);
        assert_eq!(server.type_line(line), [""; 0], "{line}");
        let edits = server.edits.borrow();
        let [edit] = &edits[..] else { unreachable!() };
        assert!(edit.outside && edit.limit.is_none());
        let Operation::Block(operation) = &edit.operation else {
            unreachable!()
        };
        let mut found = 0;
        for y in operation.bounds().section_heights() {
            let mut new = SectionContent::keep(y);
            operation.compute(SectionPos::new(0, y, 0), &world, &mut new);
            found += BlockIndex::all()
                .filter(|&at| new.blocks.get(at) == dirt)
                .count();
        }
        assert_eq!(found, changed, "{line}");
    }
}
