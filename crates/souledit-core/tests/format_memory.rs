//! Loading and saving a file takes little memory besides the clipboard. Alone in its program,
//! because the allocator counts for all threads.

use std::io::{Cursor, Write};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use flate2::Compression;
use flate2::write::GzEncoder;
use souledit_core::clipboard::{Clipboard, ContentBuilder, HeldClipboard, Room};
use souledit_core::common::biome::BiomeTable;
use souledit_core::common::pos::{BlockBox, BlockIndex, BlockPos};
use souledit_core::common::section::{BlockSet, Section};
use souledit_core::common::state::StateId;
use souledit_core::common::testing::Rng;
use souledit_core::engine::Memory;
use souledit_core::format::{Format, LoadOrder, Loading, MOST_UNPACKED, SaveOrder, Saving};
use souledit_core::sim::states;

#[global_allocator]
static ALLOC: alloc_counter::Counting = alloc_counter::Counting;

/// What a load or a save may take besides the blocks.
const MOST: usize = 1 << 20;

/// A file in memory that was reserved before.
#[derive(Clone)]
struct Shared(Arc<Mutex<Vec<u8>>>);

impl Write for Shared {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let mut file = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        file.extend(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Hills of a few kinds of blocks. Neither the box nor what is in it meets the sections.
#[allow(clippy::unwrap_used, reason = "a failure fails the test")]
fn hills(bounds: BlockBox, memory: &Arc<Memory>) -> HeldClipboard {
    let states = states();
    let state = |text: &str| states.parse(text).unwrap();
    let ground = ["stone", "dirt", "sand", "grass_block"].map(state);
    let mut rng = Rng::new(1);
    let mut builder = ContentBuilder::new(&bounds, Room::of(Arc::clone(memory))).unwrap();
    for chunk in bounds.chunks() {
        for y in bounds.section_heights() {
            let at = chunk.section(y);
            let mut section = Section::uniform(StateId::KEEP);
            section.fill_set(&BlockSet::from_box(at, &bounds), state("air"));
            let top = 12 + (chunk.x * 5 + chunk.z * 3).rem_euclid(9);
            let inside = BlockSet::from_box(at, &bounds);
            let below = |block: &BlockIndex| {
                at.block(*block).y < top + i32::from(block.get().is_multiple_of(4))
            };
            let below: BlockSet = inside.iter().filter(below).collect();
            section.fill_with(&below, &ground, |_| rng.below(40) as usize / 11);
            builder.put(at, &mut section, Vec::new(), None).unwrap();
        }
    }
    let clipboard = Clipboard::new(bounds, bounds.min());
    clipboard.fill(Ok(builder.finish(Vec::new()).unwrap()));
    HeldClipboard::new(Arc::new(clipboard))
}

/// Loads a file whose clipboard takes so many bytes.
#[allow(clippy::unwrap_used, reason = "a failure fails the test")]
fn load(name: &str, bytes: Vec<u8>, content: usize) {
    let order = LoadOrder {
        file: Box::new(Cursor::new(bytes)),
        format: None,
        states: Arc::new(states()),
        biomes: Arc::new(BiomeTable::new(["minecraft:plains"])),
        room: Room::of(Arc::new(Memory::new(64 << 20))),
        max_unpacked: MOST_UNPACKED,
        max_volume: u64::MAX,
        max_block_entities: 0,
        max_entities: 0,
        upgraders: None,
        without_commands: false,
    };
    let start = Instant::now();
    let mut longest = std::time::Duration::ZERO;
    let (loaded, usage) = alloc_counter::measure(|| {
        let mut loading = Loading::new(order).unwrap();
        loop {
            let step = Instant::now();
            let loaded = loading.step().unwrap();
            longest = longest.max(step.elapsed());
            if let Some(loaded) = loaded {
                return loaded;
            }
        }
    });
    println!(
        "{name}: loaded in {:?}, longest step {longest:?}, {usage:?}",
        start.elapsed()
    );
    let loaded = loaded.clipboard.content().unwrap().bytes();
    // For a moment a section exists twice, and lists of sections do.
    assert!(
        usage.peak_bytes < loaded.max(content) * 5 / 4 + MOST,
        "{name}: {usage:?}, {loaded}"
    );
}

/// A file of Litematica with two regions far from each other, the second one from its highest
/// corner on. The lower third of each is mixed blocks, the rest air.
#[allow(clippy::unwrap_used, reason = "a failure fails the test")]
fn regions() -> Vec<u8> {
    fn name(kind: u8, name: &str, into: &mut Vec<u8>) {
        into.push(kind);
        into.extend(u16::try_from(name.len()).unwrap().to_be_bytes());
        into.extend(name.as_bytes());
    }
    let mut rng = Rng::new(1);
    let mut file = Vec::new();
    name(10, "", &mut file);
    name(3, "MinecraftDataVersion", &mut file);
    file.extend(4000_i32.to_be_bytes());
    name(10, "Regions", &mut file);
    for (region, corner, sign) in [("a", 5, 1), ("b", 755, -1)] {
        name(10, region, &mut file);
        for (what, three) in [
            ("Position", [corner, 1, 7]),
            ("Size", [250 * sign, 40, 250]),
        ] {
            name(10, what, &mut file);
            for (axis, number) in ["x", "y", "z"].into_iter().zip(three) {
                name(3, axis, &mut file);
                file.extend(i32::to_be_bytes(number));
            }
            file.push(0);
        }
        // 3 bits for each block.
        let longs = (250_u32 * 250 * 40 * 3).div_ceil(64);
        name(12, "BlockStates", &mut file);
        file.extend(longs.to_be_bytes());
        for long in 0..longs {
            let random = rng.next_u64() & rng.next_u64() & rng.next_u64();
            let is_ground = long < longs / 3;
            file.extend(if is_ground { random } else { 0 }.to_be_bytes());
        }
        name(9, "BlockStatePalette", &mut file);
        file.extend([10, 0, 0, 0, 8]);
        let blocks = [
            "air", "stone", "dirt", "sand", "glass", "red_wool", "stone", "dirt",
        ];
        for block in blocks {
            name(8, "Name", &mut file);
            file.extend(u16::try_from(block.len()).unwrap().to_be_bytes());
            file.extend(block.as_bytes());
            file.push(0);
        }
        file.push(0);
    }
    file.extend([0, 0]);
    let mut packed = GzEncoder::new(Vec::new(), Compression::fast());
    packed.write_all(&file).unwrap();
    packed.finish().unwrap()
}

#[test]
#[allow(clippy::unwrap_used, reason = "a failure fails the test")]
fn a_large_file_streams() {
    let states = Arc::new(states());
    let biomes = Arc::new(BiomeTable::new(["minecraft:plains"]));
    let memory = Arc::new(Memory::new(64 << 20));
    for (name, width) in [("sponge.3", 250), ("structure", 25)] {
        let far = BlockPos::new(504, 40, 6 + width);
        let held = hills(BlockBox::new(BlockPos::new(5, 1, 7), far), &memory);
        let content = held.clipboard.content().unwrap().bytes();
        let format = Format::named(name).unwrap();
        let file = Shared(Arc::new(Mutex::new(Vec::with_capacity(64 << 20))));
        let order = SaveOrder {
            file: Box::new(file.clone()),
            format,
            held: held.clone(),
            states: Arc::clone(&states),
            biomes: Arc::clone(&biomes),
            time_ms: 0,
            room: Room::of(Arc::clone(&memory)),
        };
        let start = Instant::now();
        let ((), usage) = alloc_counter::measure(|| {
            let mut saving = Saving::new(order).unwrap();
            while saving.step().unwrap().is_none() {}
        });
        let bytes = file.0.lock().unwrap().clone();
        println!(
            "{name}: {} bytes saved in {:?}, {usage:?}",
            bytes.len(),
            start.elapsed()
        );
        assert!(usage.peak_bytes < MOST, "{name}: {usage:?}");

        load(name, bytes, content);
    }
    load("litematic", regions(), 0);
}
