//! Speed of expressions: single runs, and masks and patterns per section of 4096 blocks.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use souledit_core::common::pos::{BlockPos, SectionPos};
use souledit_core::common::random::PositionRandom;
use souledit_core::common::section::{BlockSet, SectionContent};
use souledit_core::expr::{Expression, Memory, Place, Variables};
use souledit_core::sim::landscape;
use souledit_core::{mask, pattern};

const AT: SectionPos = SectionPos::new(0, 1, 0);

const TORUS: &str = "(0.75-sqrt(x^2+y^2))^2+z^2 < 0.25^2";
const LOOP: &str = "a=0;for(i=1,20){a+=x*i;if(a>50)break}a";

const XYZ: Variables<'_> = Variables {
    names: &["x", "y", "z"],
    world: false,
};

#[allow(clippy::expect_used, reason = "a benchmark may stop")]
fn runs(c: &mut Criterion) {
    let mut group = c.benchmark_group("expression");
    for (name, text) in [
        ("sphere", "x^2+y^2+z^2<100"),
        ("torus", TORUS),
        ("waves", "sin(x/5)*3+cos(z/7)*2>y"),
        ("loop", LOOP),
        ("perlin", "perlin(1,x,y,z,0.1,4,0.5)>0.2"),
    ] {
        let expression = Expression::parse(text, XYZ).expect("an expression");
        let mut frame = expression.frame();
        let mut shared = Memory::new();
        let mut place = Place {
            at: BlockPos::new(1, 2, 3),
            random: PositionRandom::new(1),
            world: None,
            shared: &mut shared,
        };
        group.bench_function(name, |b| {
            b.iter(|| expression.run(&mut frame, black_box(&[3.5, 1.0, -2.0]), &mut place));
        });
    }
    group.bench_function("parse", |b| {
        b.iter(|| Expression::parse(black_box(TORUS), XYZ));
    });
    group.finish();
}

#[allow(clippy::expect_used, reason = "a benchmark may stop")]
fn sections(c: &mut Criterion) {
    let (world, context) = landscape(1);
    let mut group = c.benchmark_group("expression_section");
    for (name, text) in [
        ("mask_height", "=y<20"),
        ("mask_sphere", "=x^2+y^2+z^2<400"),
        ("mask_query", "=queryRel(0,1,0,0,0)"),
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
    let pattern = pattern::parse("=(x+y+z)%2<1?1:3", &context).expect("a pattern");
    let mut new = SectionContent::keep(1);
    group.bench_function("pattern", |b| {
        b.iter(|| {
            new.reset(1);
            pattern.fill(black_box(AT), &world, &BlockSet::FULL, &mut new);
        });
    });
    group.finish();
}

criterion_group!(benches, runs, sections);
criterion_main!(benches);
