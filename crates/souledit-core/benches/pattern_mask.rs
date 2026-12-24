//! Speed of patterns and masks per section of 4096 blocks, on random blocks of 13 kinds: harder
//! than any terrain, where most sections have fewer kinds and most neighbours are equal.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use souledit_core::common::pos::{BlockPos, SectionPos};
use souledit_core::common::section::{BlockSet, SectionContent};
use souledit_core::sim::landscape;
use souledit_core::{mask, pattern};

const AT: SectionPos = SectionPos::new(0, 1, 0);

#[allow(clippy::expect_used, reason = "a benchmark may stop")]
fn masks(c: &mut Criterion) {
    let (world, mut context) = landscape(1);
    context.origin = Some(BlockPos::new(8, 24, 8));
    let mut group = c.benchmark_group("mask");
    for (name, text) in [
        ("state", "stone"),
        ("states", "stone,dirt,##wool"),
        ("above", ">air"),
        ("neighbors", "~stone"),
        ("neighbors_counted", "~[stone][2][4]"),
        ("surface", "#surface"),
        ("states_and_above", "stone,dirt >air"),
        ("offset", "#offset[3][5][1][stone]"),
        ("random", "%50"),
        ("biome", "$plains"),
        ("simplex", "#simplex[10][0][50]"),
        ("light", "#light[0][7]"),
        ("distance", "{[2][8]"),
        ("slope", "/[0d][45d]"),
    ] {
        let mask = mask::parse(text, &context).expect("a mask");
        group.bench_function(name, |b| {
            b.iter(|| {
                let mut set = BlockSet::FULL;
                mask.retain(black_box(AT), &world, &mut set);
                set
            });
        });
    }
    group.finish();
}

#[allow(clippy::expect_used, reason = "a benchmark may stop")]
fn patterns(c: &mut Criterion) {
    let (world, context) = landscape(1);
    let mut group = c.benchmark_group("pattern");
    let mut new = SectionContent::keep(1);
    for (name, text) in [
        ("single", "stone"),
        ("mix_of_two", "stone,dirt"),
        ("mix_of_four", "40%stone,30%dirt,20%sand,10%#existing"),
        ("any_state", "*oak_stairs"),
        ("mix_with_kind", "stone,^spruce_stairs"),
        ("kind", "^spruce_stairs"),
        ("kinds_of_tag", "^##stairs"),
        ("mask", "#mask[#solid][stone][dirt]"),
        ("offset", "#offset[3][5][1][#existing]"),
        ("spread", "#spread[3][3][3][#existing]"),
        ("linear", "#linear[stone,dirt,sand]"),
        ("linear3d", "#linear3d[stone,dirt,sand]"),
        ("biome", "$plains"),
        ("simplex", "#simplex[stone,dirt,sand]"),
        ("perlin", "#perlin[stone,dirt,sand]"),
        ("voronoi", "#voronoi[stone,dirt,sand]"),
        ("ridged", "#rmf[stone,dirt,sand]"),
        ("perlin_formula", "=perlin(0,x/10,y/10,z/10,1,1,0.5)>0?1:3"),
        ("lighten", "#lighten"),
        ("angle_color", "#anglecolor"),
        ("surface_spread", "#surfacespread[3][#existing]"),
    ] {
        let pattern = pattern::parse(text, &context).expect("a pattern");
        group.bench_function(name, |b| {
            b.iter(|| {
                new.reset(1);
                pattern.fill(black_box(AT), &world, &BlockSet::FULL, &mut new);
            });
        });
    }
    group.finish();
}

#[allow(clippy::expect_used, reason = "a benchmark may stop")]
fn reading(c: &mut Criterion) {
    let context = landscape(1).1;
    let mut group = c.benchmark_group("parse");
    group.bench_function("mask", |b| {
        b.iter(|| mask::parse(black_box("!stone,dirt >#air"), &context).expect("a mask"));
    });
    group.bench_function("pattern", |b| {
        b.iter(|| pattern::parse(black_box("70%stone,30%dirt"), &context).expect("a pattern"));
    });
    group.finish();
}

criterion_group!(benches, masks, patterns, reading);
criterion_main!(benches);
