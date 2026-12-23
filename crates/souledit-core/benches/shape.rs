//! Speed of the selection shapes: per section inside, outside and on the border, and of the
//! volume of a selection near the default limit.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use souledit_core::common::pos::{BlockBox, BlockPos, SectionPos};
use souledit_core::common::shape::{
    Cylinder, Ellipsoid, FoundBlocks, Hull, Polygon, Region, Shape,
};
use souledit_core::common::testing::Rng;

/// Sections of the shape: one full, one empty, and all others in turn.
fn sections(shape: &dyn Region) -> (SectionPos, SectionPos, Vec<SectionPos>) {
    let area = shape.bounds();
    let (mut full, mut empty) = (None, area.grown(40).min().section());
    let mut border = Vec::new();
    for chunk in area.chunks() {
        for section in area.section_heights().map(|y| chunk.section(y)) {
            let blocks = shape.blocks_in(section);
            if blocks.is_full() {
                full = Some(section);
            } else if blocks.is_empty() {
                empty = section;
            } else {
                border.push(section);
            }
        }
    }
    (full.unwrap_or(empty), empty, border)
}

#[allow(clippy::expect_used, reason = "a benchmark may stop")]
fn shapes(c: &mut Criterion) {
    let at = BlockPos::new;
    let area = BlockBox::new(at(-181, -181, -181), at(181, 181, 181));
    let mut rng = Rng::new(3);
    let mut on_sphere = || {
        let next = [(); 3].map(|()| f64::from(rng.below(2001)) - 1000.0);
        let length = next.iter().map(|n| n * n).sum::<f64>().sqrt().max(1.0);
        #[allow(clippy::cast_possible_truncation, reason = "at most 230")]
        next.map(|n| (n / length * 230.0) as i32)
    };
    let points: Vec<_> = (0..20).map(|_| on_sphere()).collect();
    let corners: Vec<_> = (0..20)
        .map(|n| {
            let (sin, cos) = (f64::from(n) / 20.0 * std::f64::consts::TAU).sin_cos();
            let radius = if n % 2 == 0 { 250.0 } else { 140.0 };
            #[allow(clippy::cast_possible_truncation, reason = "at most 250")]
            [cos, sin].map(|n| (n * radius) as i32)
        })
        .collect();
    let points: Vec<_> = points.into_iter().map(|[x, y, z]| at(x, y, z)).collect();
    let sphere = Ellipsoid::new(at(0, 0, 0), [225.0; 3]);
    let found = sphere.bounds();
    let found = found.chunks().flat_map(|chunk| {
        let sections = found.section_heights().map(move |y| chunk.section(y));
        sections.map(|section| (section, sphere.blocks_in(section)))
    });
    let shapes: [(&str, Box<dyn Region>); 6] = [
        ("cuboid", Box::new(area)),
        ("ellipsoid", Box::new(sphere)),
        ("cylinder", Box::new(Cylinder::inside(&area))),
        (
            "polygon",
            Box::new(Polygon::new(&corners, [-120, 120]).expect("corners")),
        ),
        ("convex", Box::new(Hull::new(&points).expect("points"))),
        ("fuzzy", Box::new(FoundBlocks::new(found).expect("blocks"))),
    ];
    for (name, shape) in &shapes {
        let mut group = c.benchmark_group(format!("shape_{name}"));
        let (full, empty, border) = sections(&**shape);
        let shape = black_box(&**shape);
        group.bench_function("inside", |b| b.iter(|| shape.blocks_in(black_box(full))));
        group.bench_function("outside", |b| b.iter(|| shape.blocks_in(black_box(empty))));
        let mut next = border.iter().cycle();
        group.bench_function("border", |b| {
            b.iter(|| next.next().map(|&section| shape.blocks_in(section)));
        });
        group.bench_function("volume", |b| b.iter(|| shape.volume()));
        group.finish();
    }
    c.bench_function("shape_convex/build", |b| {
        b.iter(|| Hull::new(black_box(&points)));
    });
}

criterion_group!(benches, shapes);
criterion_main!(benches);
