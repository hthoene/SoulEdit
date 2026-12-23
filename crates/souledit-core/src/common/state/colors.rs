//! The colours of blocks, for patterns that look for a similar one. They are those of maps: the
//! server tells the number of each state's. Everything that asks for a colour asks here.

use super::{Block, BlockId, Fact, StateId, StateSet, StateTable};

/// The colours by their number, from 1 on, as the format of map files is publicly described.
const ON_MAPS: [u32; 61] = [
    0x7f_b238, 0xf7_e9a3, 0xc7_c7c7, 0xff_0000, 0xa0_a0ff, 0xa7_a7a7, 0x00_7c00, 0xff_ffff,
    0xa4_a8b8, 0x97_6d4d, 0x70_7070, 0x40_40ff, 0x8f_7748, 0xff_fcf5, 0xd8_7f33, 0xb2_4cd8,
    0x66_99d8, 0xe5_e533, 0x7f_cc19, 0xf2_7fa5, 0x4c_4c4c, 0x99_9999, 0x4c_7f99, 0x7f_3fb2,
    0x33_4cb2, 0x66_4c33, 0x66_7f33, 0x99_3333, 0x19_1919, 0xfa_ee4d, 0x5c_dbd5, 0x4a_80ff,
    0x00_d93a, 0x81_5631, 0x70_0200, 0xd1_b1a1, 0x9f_5224, 0x95_576c, 0x70_6c8a, 0xba_8524,
    0x67_7535, 0xa0_4d4e, 0x39_2923, 0x87_6b62, 0x57_5c5c, 0x7a_4958, 0x4c_3e5c, 0x4c_3223,
    0x4c_522a, 0x8e_3c2e, 0x25_1610, 0xbd_3031, 0x94_3f61, 0x5c_191d, 0x16_7e86, 0x3a_8e8c,
    0x56_2c3e, 0x14_b485, 0x64_6464, 0xd8_af93, 0x7f_a796,
];

/// Words in the names of blocks that do not stay as they are where they are put, that one can look
/// through, or that nobody can take away or wants back.
const UNFIT: [&str; 10] = [
    "bedrock",
    "concrete_powder",
    "coral_block",
    "gravel",
    "glass",
    "ice",
    "infested",
    "leaves",
    "slime",
    "tnt",
];

/// A colour in Oklab (Björn Ottosson, "A perceptual color space for image processing", 2020), in
/// which distances are what eyes see.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    /// 0 for black to 1 for white.
    pub lightness: f32,
    /// From green to red.
    pub red: f32,
    /// From blue to yellow.
    pub yellow: f32,
}

/// The blocks of one server that can stand for a colour.
#[derive(Clone, Debug)]
pub struct BlockColors(Vec<(BlockId, Color)>);

/// What a block has to be like to stand for a colour.
#[derive(Clone, Copy, Debug)]
pub struct Wanted<'a> {
    /// The colour.
    pub color: Color,
    /// The lowest and highest lightness.
    pub lightness: (f32, f32),
    /// States that may not be put.
    pub forbidden: &'a StateSet,
}

impl Color {
    /// The colour of `0xrrggbb`.
    pub fn rgb(rgb: u32) -> Self {
        let [_, red, green, blue] = rgb.to_be_bytes();
        let [r, g, b] = [red, green, blue].map(|part| {
            let part = f32::from(part) / 255.0;
            if part <= 0.040_45 {
                part / 12.92
            } else {
                ((part + 0.055) / 1.055).powf(2.4)
            }
        });
        let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
        let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
        let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
        Self {
            lightness: 0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
            red: 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
            yellow: 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
        }
    }

    /// How different two colours look, squared.
    pub fn distance(self, other: Self) -> f32 {
        let lightness = self.lightness - other.lightness;
        let (red, yellow) = (self.red - other.red, self.yellow - other.yellow);
        lightness * lightness + red * red + yellow * yellow
    }
}

impl BlockColors {
    /// Finds the full blocks of the table that have a colour and stay as they are.
    pub(super) fn new(table: &StateTable) -> Self {
        let color = |(place, block): (u16, &Block)| {
            let state = block.default_state();
            let has_data = table.with_fact(Fact::BlockEntity).contains(state);
            let color = color(table, state).filter(|_| !has_data && stays(block.name()))?;
            Some((BlockId(place), color))
        };
        Self((0..).zip(table.blocks()).filter_map(color).collect())
    }

    /// The blocks that come nearest to a colour, the best first. Of equally near ones the first of
    /// the server's list wins.
    pub fn nearest<const N: usize>(
        &self,
        table: &StateTable,
        wanted: &Wanted<'_>,
    ) -> [Option<BlockId>; N] {
        let mut best = [(f32::INFINITY, None); N];
        let (low, high) = wanted.lightness;
        for &(block, color) in &self.0 {
            if !(low..=high).contains(&color.lightness) {
                continue;
            }
            let distance = color.distance(wanted.color);
            let place = best.partition_point(|(other, _)| *other <= distance);
            let state = table.block(block).default_state();
            if place < N && !wanted.forbidden.contains(state) {
                best[place..].rotate_right(1);
                best[place] = (distance, Some(block));
            }
        }
        best.map(|(_, block)| block)
    }
}

/// The colour of a full cube.
pub fn color(table: &StateTable, state: StateId) -> Option<Color> {
    let number = usize::from(table.map_color(state)).checked_sub(1)?;
    let is_cube = table.with_fact(Fact::FullCube).contains(state);
    let rgb = ON_MAPS.get(number).filter(|_| is_cube)?;
    Some(Color::rgb(*rgb))
}

/// Whether a block keeps its look: it does not fall, melt, wither or turn green.
fn stays(name: &str) -> bool {
    let name = name.rsplit(':').next().unwrap_or(name);
    let weathers =
        name.contains("copper") && !name.starts_with("waxed_") && !name.ends_with("_ore");
    let is_sand = matches!(name, "sand" | "red_sand");
    !weathers && !is_sand && !UNFIT.iter().any(|word| name.contains(word))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::states;

    #[test]
    fn the_nearest_block_is_found_among_those_that_may_be_put() {
        let table = states();
        let name = |id: Option<BlockId>| id.map(|id| table.block(id).name());
        let forbidden = StateSet::new();
        let wanted = |rgb| Wanted {
            color: Color::rgb(rgb),
            lightness: (0.0, 1.1),
            forbidden: &forbidden,
        };
        let first = |wanted: &Wanted<'_>| name(table.colors().nearest::<1>(&table, wanted)[0]);
        assert_eq!(first(&wanted(0xa0_2020)), Some("minecraft:red_wool"));
        // Sand would be nearer, but falls.
        assert_ne!(first(&wanted(0xf7_e9a3)), Some("minecraft:sand"));
        let forbidden = [table.parse("red_wool").unwrap()].into_iter().collect();
        let other = Wanted {
            forbidden: &forbidden,
            ..wanted(0xa0_2020)
        };
        assert_ne!(first(&other), Some("minecraft:red_wool"));

        let of = |text| color(&table, table.parse(text).unwrap());
        assert_eq!(of("sand"), Some(Color::rgb(0xf7_e9a3)));
        assert_eq!((of("water"), of("oak_fence")), (None, None));
    }

    #[test]
    fn blocks_that_change_are_never_chosen() {
        for name in [
            "infested_stone",
            "copper_block",
            "red_concrete_powder",
            "blue_ice",
            "tnt",
            "red_sand",
        ] {
            assert!(!stays(name), "{name}");
        }
        for name in [
            "waxed_copper_block",
            "copper_ore",
            "sandstone",
            "minecraft:red_concrete",
        ] {
            assert!(stays(name), "{name}");
        }
    }

    #[test]
    fn oklab_has_its_known_values() {
        let white = Color::rgb(0xff_ffff);
        assert!((white.lightness - 1.0).abs() < 1e-3 && white.red.abs() < 1e-3);
        let red = Color::rgb(0xff_0000);
        let known = Color {
            lightness: 0.628,
            red: 0.225,
            yellow: 0.126,
        };
        assert!(red.distance(known).sqrt() < 2e-3, "{red:?}");
    }
}
