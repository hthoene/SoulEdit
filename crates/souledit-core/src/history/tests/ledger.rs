//! The list of all edits: what it finds, and how it is found again.

use super::rollback::{Many, OVERWORLD};
use super::*;
use crate::history::{Inspection, Page};

/// Everybody who has changed a block, and what is told about it, newest first.
fn page(many: &Many, at: BlockPos, skip: usize, most: usize) -> Page {
    let place = (OVERWORLD.to_owned(), at);
    let ledger = Arc::clone(&many.ledger);
    let mut inspection = Inspection::new(ledger, many.sim.tables.clone(), place, (skip, most));
    loop {
        if let Some(page) = inspection.step().unwrap() {
            return page;
        }
    }
}

fn whose(page: &Page) -> Vec<&str> {
    page.touches.iter().map(|t| &*t.session).collect()
}

#[test]
fn a_block_tells_who_has_changed_it_with_what_was_there() {
    let mut many = Many::new(1);
    let at = BlockPos::new(5, 6, 7);
    let block = BlockBox::new(at, at);
    many.fill("anna", block, "dirt");
    many.fill("bert", area([0, 0, 0], [31, 31, 31]), "sand");
    many.fill("anna", block, "glass");
    many.fill("anna", area([0, 0, 0], [31, 3, 31]), "dirt");
    let found = page(&many, at, 0, 10);
    assert_eq!(whose(&found), ["anna", "bert", "anna"]);
    let sides = |n: usize| {
        let touch = &found.touches[n];
        (&*touch.before, &*touch.after)
    };
    assert_eq!(sides(0), ("minecraft:sand", "minecraft:glass"));
    assert_eq!(sides(1), ("minecraft:dirt", "minecraft:sand"));
    assert_eq!(sides(2), ("minecraft:stone", "minecraft:dirt"));
    assert!(found.touches[0].command == "//scatter" && !found.has_more);

    let first = page(&many, at, 0, 2);
    assert!(first.has_more && first.touches == found.touches[..2]);
    let second = page(&many, at, 2, 2);
    assert!(!second.has_more && second.touches == found.touches[2..]);

    // An edit that is undone is none, and one that is repeated is the latest.
    many.replay("bert", Undo);
    assert_eq!(whose(&page(&many, at, 0, 10)), ["anna", "anna"]);
    many.replay("bert", Redo);
    assert_eq!(whose(&page(&many, at, 0, 10)), ["bert", "anna", "anna"]);
}

#[test]
fn a_lost_ledger_is_read_from_the_files_again() {
    let mut many = Many::new(2);
    let at = BlockPos::new(1, 1, 1);
    let all = area([0, 0, 0], [31, 31, 31]);
    for (name, block) in [("anna", "dirt"), ("bert", "sand"), ("anna", "glass")] {
        many.fill(name, all, block);
    }
    let expected = page(&many, at, 0, 10);
    assert_eq!(expected.touches.len(), 3);
    let whole = many.log.content("edits.log").unwrap();

    // Lost while the server runs, and the next edit makes a new one.
    many.log.remove("edits.log").unwrap();
    many.fill("cleo", BlockBox::new(at, at), "dirt");
    assert_eq!(page(&many, at, 1, 10), expected);
    // Lost before a start, not ours, or nothing but its beginning.
    for content in [None, Some(b"other".to_vec()), Some(whole[..8].to_vec())] {
        many.log.remove("edits.log").unwrap();
        let is_empty_but_whole = content.as_ref().is_some_and(|content| content.len() == 8);
        if let Some(content) = content {
            many.log.set_content("edits.log", content);
        }
        many.restart();
        if is_empty_but_whole {
            // Nothing tells that something is missing, so somebody has to ask for it.
            assert_eq!(page(&many, at, 0, 10).touches, []);
            while !many.ledger.import().unwrap() {}
        }
        assert_eq!(page(&many, at, 1, 10), expected);
    }
    // Cut in a line: only this one is lost, and the next one takes its place.
    let content = many.log.content("edits.log").unwrap();
    let cut = content[..content.len() - 5].to_vec();
    many.log.set_content("edits.log", cut);
    many.restart();
    assert_eq!(page(&many, at, 0, 10), expected);
    many.fill("cleo", all, "sand");
    assert_eq!(page(&many, at, 1, 10), expected);
}

#[test]
fn an_edit_is_found_after_a_crash_and_files_that_are_gone_are_forgotten() {
    let mut many = Many::new(3);
    let at = BlockPos::new(1, 1, 1);
    let all = area([0, 0, 0], [31, 31, 31]);
    many.fill("anna", all, "dirt");
    // The server stops before the edit is closed: neither list knows it.
    let index = many.disk("bert").content("index");
    let log = many.log.content("edits.log").unwrap();
    many.fill("bert", all, "sand");
    match index {
        Some(index) => many.disk("bert").set_content("index", index),
        None => many.disk("bert").remove("index").unwrap(),
    }
    many.log.set_content("edits.log", log);
    many.restart();
    assert_eq!(whose(&page(&many, at, 0, 10)), ["bert", "anna"]);

    // Most edits are deleted with their files.
    many.sim.limits.edits = 1;
    let one = BlockBox::new(at, at);
    for number in 0..1_100 {
        many.fill("cleo", one, ["dirt", "sand"][number % 2]);
    }
    let size = many.log.content("edits.log").unwrap().len();
    many.restart();
    assert!(many.log.content("edits.log").unwrap().len() < size / 100);
    assert_eq!(whose(&page(&many, at, 0, 10)), ["cleo", "bert", "anna"]);
}
