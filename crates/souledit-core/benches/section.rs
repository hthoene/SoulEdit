//! Speed of the data types every edit goes through, per section of 4096 blocks.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use souledit_core::common::nbt::{EncodedCompound, Limits, Tag, parse};
use souledit_core::common::pos::{BlockBox, BlockIndex, BlockPos, SectionPos};
use souledit_core::common::section::{BlockSet, PackedSection, Section};
use souledit_core::common::state::{Axis, StateId, StateSet, Turn};
use souledit_core::common::testing::Rng;
use souledit_core::sim;

#[allow(clippy::expect_used, reason = "a benchmark may stop")]
fn id(n: u32) -> StateId {
    StateId::new(n).expect("a small number")
}

/// Layers of a few states with random ores in them.
#[allow(clippy::expect_used, reason = "a benchmark may stop")]
fn terrain(kinds: u32) -> Section {
    let mut rng = Rng::new(7);
    let palette: Vec<_> = (0..kinds).map(id).collect();
    let indices: Vec<_> = BlockIndex::all()
        .map(|i| {
            let kind = if rng.below(10) == 0 {
                rng.below(kinds)
            } else {
                u32::try_from(i.get() >> 10).expect("a small number") % kinds
            };
            u16::try_from(kind).expect("a small number")
        })
        .collect();
    let mut section = Section::uniform(id(0));
    section.load(&palette, &indices).expect("a valid section");
    section
}

fn states(ids: impl IntoIterator<Item = u32>) -> StateSet {
    ids.into_iter().map(id).collect()
}

#[allow(clippy::expect_used, reason = "a benchmark may stop")]
fn sections(c: &mut Criterion) {
    let mut group = c.benchmark_group("section");
    let old = terrain(12);
    let mut new = Section::uniform(StateId::KEEP);

    group.bench_function("set_one_state", |b| {
        b.iter(|| {
            new.fill(StateId::KEEP);
            new.fill_set(black_box(&BlockSet::FULL), id(5));
        });
    });
    for (name, from) in [
        ("one_state", states([1])),
        ("three_states", states([1, 2, 7])),
    ] {
        group.bench_function(format!("replace_{name}"), |b| {
            b.iter(|| {
                let set = black_box(&old).matching(black_box(&from));
                new.fill(StateId::KEEP);
                new.fill_set(&set, id(5));
            });
        });
        // Includes the copy of the content to compare.
        let mut replaced = Section::uniform(StateId::KEEP);
        replaced.fill_set(&old.matching(&from), id(5));
        group.bench_function(format!("keep_unchanged_{name}"), |b| {
            b.iter(|| {
                new.copy_from(black_box(&replaced));
                new.keep_unchanged(&old).count()
            });
        });
    }
    let many = terrain(400);
    let odd = states((0..400).filter(|n| n % 2 == 1));
    group.bench_function("match_in_large_palette", |b| {
        b.iter(|| black_box(&many).matching(black_box(&odd)));
    });
    let choices: Vec<_> = (20..24).map(id).collect();
    group.bench_function("random_mix_of_four", |b| {
        b.iter(|| {
            new.fill(StateId::KEEP);
            new.fill_with(&BlockSet::FULL, black_box(&choices), |i| {
                (i.get().wrapping_mul(0x9e37_79b9) >> 13) & 3
            });
        });
    });
    let palette = old.palette().to_vec();
    let indices = *old.indices().expect("several states");
    group.bench_function("load", |b| {
        b.iter(|| new.load(black_box(&palette), black_box(&indices)));
    });
    let mut source = old.clone();
    group.bench_function("pack", |b| {
        b.iter(|| PackedSection::pack(black_box(&mut source)));
    });
    let packed = PackedSection::pack(&mut source);
    group.bench_function("unpack", |b| b.iter(|| black_box(&packed).unpack(&mut new)));
    group.finish();
}

fn sets(c: &mut Criterion) {
    let mut group = c.benchmark_group("block_set");
    let grass = terrain(12).matching(&states([1]));
    group.bench_function("above", |b| {
        b.iter(|| {
            let mut set = BlockSet::EMPTY;
            set.unite_moved(black_box(&grass), [0, 1, 0]);
            set.unite_moved(black_box(&grass), [0, -15, 0]);
            set
        });
    });
    let area = BlockBox::new(BlockPos::new(3, 3, 3), BlockPos::new(99, 12, 99));
    group.bench_function("part_of_box", |b| {
        b.iter(|| BlockSet::from_box(black_box(SectionPos::new(0, 0, 0)), black_box(&area)));
    });
    group.finish();
}

#[allow(clippy::expect_used, clippy::panic, reason = "a benchmark may stop")]
fn cold(c: &mut Criterion) {
    let mut group = c.benchmark_group("cold");
    let table = sim::states();
    let stairs = table
        .parse("oak_stairs[facing=west,half=top]")
        .expect("a known state");
    let turn = Turn::around(Axis::Y, 1);
    group.bench_function("turn_state", |b| {
        b.iter(|| table.turned(black_box(stairs), black_box(turn)));
    });
    let limits = Limits::of_bytes(1 << 20);
    let items: Vec<_> = (0..27)
        .map(|slot| format!("{{Slot:{slot}b,id:\"minecraft:stone\",count:64}}"))
        .collect();
    let chest = format!("{{id:\"minecraft:chest\",Items:[{}]}}", items.join(","));
    let Ok(Tag::Compound(chest)) = parse(&chest, limits) else {
        panic!("the chest is a compound");
    };
    let encoded = EncodedCompound::new(&chest).expect("a small compound");
    group.bench_function("nbt_encode_full_chest", |b| {
        b.iter(|| EncodedCompound::new(black_box(&chest)));
    });
    group.bench_function("nbt_decode_full_chest", |b| {
        b.iter(|| black_box(&encoded).decode(limits));
    });
    group.finish();
}

criterion_group!(benches, sections, sets, cold);
criterion_main!(benches);
