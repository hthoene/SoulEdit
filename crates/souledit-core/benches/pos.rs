//! Speed of the position arithmetic every per-block loop builds on.

use std::hint::black_box;

use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use souledit_core::common::pos::{BlockIndex, SECTION_BLOCKS, SectionPos};

fn positions(c: &mut Criterion) {
    let mut group = c.benchmark_group("pos");
    group.throughput(Throughput::Elements(SECTION_BLOCKS as u64));
    group.bench_function("section_to_blocks_and_back", |b| {
        let section = black_box(SectionPos { x: -3, y: 4, z: 7 });
        b.iter(|| {
            BlockIndex::all()
                .map(|i| section.block(i).index().get())
                .sum::<usize>()
        });
    });
    group.finish();
}

criterion_group!(benches, positions);
criterion_main!(benches);
