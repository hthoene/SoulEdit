//! What an edit has replaced, read without taking it back.

use super::*;
use crate::history::OldContent;
use crate::world::WorldAccess;

/// The world with the old content of an edit laid over it, by several jobs at once and with every
/// chunk in two halves.
fn brought_back(sim: &mut Sim, number: u32) -> Cells {
    let old = sim.history.old_content(number, &sim.tables).unwrap();
    let chunks: Vec<_> = old.chunks().collect();
    let read = |chunk: ChunkPos, y| {
        let mut sections = [sim.world.section(chunk.section(y)).unwrap().clone()];
        old.lay_over(chunk, &mut sections).unwrap();
        (chunk, sections)
    };
    let all: Vec<_> = std::thread::scope(|scope| {
        let read = &read;
        let jobs = chunks
            .iter()
            .flat_map(|&chunk| HEIGHTS.map(move |y| (chunk, y)));
        let jobs: Vec<_> = jobs
            .map(|(chunk, y)| scope.spawn(move || read(chunk, y)))
            .collect();
        jobs.into_iter().map(|job| job.join().unwrap()).collect()
    });
    for (chunk, sections) in all {
        sim.world.write(chunk, &sections).unwrap();
    }
    cells(&sim.world)
}

#[test]
fn old_content_is_what_was_there_when_the_edit_wrote() {
    for seed in 0..6 {
        let mut sim = Sim::new(seed);
        sim.edit(area([0, 0, 0], [31, 31, 31]), seed);
        let (operation, recorder) = sim.scatter(area([3, 2, 0], [31, 29, 20]), seed + 10);
        sim.submit(operation, recorder);
        // Somebody builds while the edit computes, so that the first record is not the truth.
        sim.engine.slice(&mut sim.world, 30_000_000);
        sim.executor.run_all();
        let cell = (sim.id("chest"), Some(data(900)));
        for x in 0..32 {
            sim.put(BlockPos::new(x, 5, 5), cell.clone());
        }
        let start = cells(&sim.world);
        assert_eq!(sim.finish().end, End::Done);
        let number = sim.history.entries()[1].number;
        assert!(sim.disk.content(&format!("{number:06}.seh")).is_some());
        let old = sim.history.old_content(number, &sim.tables).unwrap();
        assert!(old.is_complete() && old.removed_entities().unwrap().is_empty());
        assert_eq!(old.info().bounds, area([3, 2, 0], [31, 29, 20]));
        assert!(brought_back(&mut sim, number) == start, "seed {seed}");
        // The list of edits does not know of it.
        assert_eq!(sim.history.next(Undo).unwrap().number, number);
    }
}

#[test]
fn sections_that_a_cancelled_edit_never_wrote_have_old_content_too() {
    let mut sim = Sim::new(7);
    sim.world.write_ns = 2_000;
    let start = cells(&sim.world);
    let (operation, recorder) = sim.scatter(area([0, 0, 0], [31, 31, 31]), 1);
    sim.submit(operation, recorder);
    while cells(&sim.world) == start {
        sim.engine.slice(&mut sim.world, 30_000_000);
        sim.executor.run_all();
    }
    sim.engine.cancel(SessionId(1));
    assert_eq!(sim.finish().end, End::Cancelled);
    let old = sim.history.old_content(1, &sim.tables).unwrap();
    assert!(!old.is_complete());
    let mut sections = 0;
    for chunk in old.chunks() {
        old.each_section(chunk, HEIGHTS, |_| sections += 1).unwrap();
    }
    assert_eq!(sections, all_sections().count());
    assert!(brought_back(&mut sim, 1) == start);
}

#[test]
fn old_content_of_a_file_alone_is_whole_cut_or_refused() {
    let mut sim = Sim::new(4);
    sim.edit(area([0, 0, 0], [31, 2, 31]), 1);
    let content = sim.disk.content("000001.seh").unwrap();
    let disk = SimDisk::default();
    let read = |bytes: &[u8]| {
        disk.set_content("backup", bytes.to_vec());
        OldContent::read(disk.open("backup").unwrap(), &sim.tables)
    };
    assert_eq!(read(&content).unwrap().chunks().count(), 4);
    for length in (0..content.len()).step_by(7) {
        if let Ok(old) = read(&content[..length]) {
            assert!(!old.is_complete() && old.chunks().count() <= 4);
        }
    }
    let mut damaged = content;
    damaged[20] ^= 1;
    assert!(matches!(read(&damaged), Err(HistoryError::Damaged)));
}
