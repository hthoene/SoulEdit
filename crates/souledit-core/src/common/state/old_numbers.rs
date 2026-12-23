//! The numbers blocks had before Minecraft 1.13: a kind from 0 to 255 and a data value from 0 to
//! 15. Written down from public tables of the old game versions; the names are today's.

use super::{StateId, StateTable};

/// A number per line and its blocks by data value. `-` skips a value, `@` stands for the sixteen
/// colours in their order, and `*` marks a block whose data value only told how it stood, which
/// is not recorded. The first line with a block decides its number.
const NUMBERS: &str = "\
0 air
0 cave_air
0 void_air
1 stone granite polished_granite diorite polished_diorite andesite polished_andesite
2 grass_block
3 dirt coarse_dirt podzol
4 cobblestone
5 oak_planks spruce_planks birch_planks jungle_planks acacia_planks dark_oak_planks
6 oak_sapling spruce_sapling birch_sapling jungle_sapling acacia_sapling dark_oak_sapling
7 bedrock
9 *water
8 *water
11 *lava
10 *lava
12 sand red_sand
13 gravel
14 gold_ore
15 iron_ore
16 coal_ore
17 oak_log[axis=y] spruce_log[axis=y] birch_log[axis=y] jungle_log[axis=y] oak_log[axis=x] spruce_log[axis=x] birch_log[axis=x] jungle_log[axis=x] oak_log[axis=z] spruce_log[axis=z] birch_log[axis=z] jungle_log[axis=z] oak_wood spruce_wood birch_wood jungle_wood
18 oak_leaves spruce_leaves birch_leaves jungle_leaves
19 sponge wet_sponge
20 glass
21 lapis_ore
22 lapis_block
23 *dispenser
24 sandstone chiseled_sandstone cut_sandstone
25 note_block
26 *red_bed
27 *powered_rail
28 *detector_rail
29 *sticky_piston
30 cobweb
31 - short_grass fern
32 dead_bush
33 *piston
34 *piston_head
35 @_wool
36 *moving_piston
37 dandelion
38 poppy blue_orchid allium azure_bluet red_tulip orange_tulip white_tulip pink_tulip oxeye_daisy
39 brown_mushroom
40 red_mushroom
41 gold_block
42 iron_block
43 smooth_stone_slab[type=double] sandstone_slab[type=double] petrified_oak_slab[type=double] cobblestone_slab[type=double] brick_slab[type=double] stone_brick_slab[type=double] nether_brick_slab[type=double] quartz_slab[type=double] smooth_stone smooth_sandstone - - - - - smooth_quartz
44 smooth_stone_slab[type=bottom] sandstone_slab[type=bottom] petrified_oak_slab[type=bottom] cobblestone_slab[type=bottom] brick_slab[type=bottom] stone_brick_slab[type=bottom] nether_brick_slab[type=bottom] quartz_slab[type=bottom] smooth_stone_slab[type=top] sandstone_slab[type=top] petrified_oak_slab[type=top] cobblestone_slab[type=top] brick_slab[type=top] stone_brick_slab[type=top] nether_brick_slab[type=top] quartz_slab[type=top]
45 bricks
46 tnt
47 bookshelf
48 mossy_cobblestone
49 obsidian
50 *torch
50 *wall_torch
51 *fire
52 spawner
53 *oak_stairs
54 *chest
55 *redstone_wire
56 diamond_ore
57 diamond_block
58 crafting_table
59 wheat[age=0] wheat[age=1] wheat[age=2] wheat[age=3] wheat[age=4] wheat[age=5] wheat[age=6] wheat[age=7]
60 farmland[moisture=0] farmland[moisture=1] farmland[moisture=2] farmland[moisture=3] farmland[moisture=4] farmland[moisture=5] farmland[moisture=6] farmland[moisture=7]
61 *furnace[lit=false]
62 *furnace[lit=true]
63 *oak_sign
64 *oak_door
65 *ladder
66 *rail
67 *cobblestone_stairs
68 *oak_wall_sign
69 *lever
70 *stone_pressure_plate
71 *iron_door
72 *oak_pressure_plate
73 redstone_ore[lit=false]
74 redstone_ore[lit=true]
75 *redstone_torch[lit=false]
75 *redstone_wall_torch[lit=false]
76 *redstone_torch[lit=true]
76 *redstone_wall_torch[lit=true]
77 *stone_button
78 snow[layers=1] snow[layers=2] snow[layers=3] snow[layers=4] snow[layers=5] snow[layers=6] snow[layers=7] snow[layers=8]
79 ice
80 snow_block
81 cactus
82 clay
83 sugar_cane
84 *jukebox
85 oak_fence
86 *carved_pumpkin
87 netherrack
88 soul_sand
89 glowstone
90 *nether_portal
91 *jack_o_lantern
92 cake[bites=0] cake[bites=1] cake[bites=2] cake[bites=3] cake[bites=4] cake[bites=5] cake[bites=6]
93 *repeater[powered=false]
94 *repeater[powered=true]
95 @_stained_glass
96 *oak_trapdoor
97 infested_stone infested_cobblestone infested_stone_bricks infested_mossy_stone_bricks infested_cracked_stone_bricks infested_chiseled_stone_bricks
98 stone_bricks mossy_stone_bricks cracked_stone_bricks chiseled_stone_bricks
99 *brown_mushroom_block - - - - - - - - - *mushroom_stem
100 *red_mushroom_block
101 iron_bars
102 glass_pane
103 melon
104 *pumpkin_stem
104 *attached_pumpkin_stem
105 *melon_stem
105 *attached_melon_stem
106 *vine
107 *oak_fence_gate
108 *brick_stairs
109 *stone_brick_stairs
110 mycelium
111 lily_pad
112 nether_bricks
113 nether_brick_fence
114 *nether_brick_stairs
115 nether_wart[age=0] nether_wart[age=1] nether_wart[age=2] nether_wart[age=3]
116 enchanting_table
117 *brewing_stand
118 cauldron water_cauldron[level=1] water_cauldron[level=2] water_cauldron[level=3]
119 end_portal
120 *end_portal_frame
121 end_stone
122 dragon_egg
123 redstone_lamp[lit=false]
124 redstone_lamp[lit=true]
125 oak_slab[type=double] spruce_slab[type=double] birch_slab[type=double] jungle_slab[type=double] acacia_slab[type=double] dark_oak_slab[type=double]
126 oak_slab[type=bottom] spruce_slab[type=bottom] birch_slab[type=bottom] jungle_slab[type=bottom] acacia_slab[type=bottom] dark_oak_slab[type=bottom] - - oak_slab[type=top] spruce_slab[type=top] birch_slab[type=top] jungle_slab[type=top] acacia_slab[type=top] dark_oak_slab[type=top]
127 *cocoa
128 *sandstone_stairs
129 emerald_ore
130 *ender_chest
131 *tripwire_hook
132 *tripwire
133 emerald_block
134 *spruce_stairs
135 *birch_stairs
136 *jungle_stairs
137 *command_block
138 beacon
139 cobblestone_wall mossy_cobblestone_wall
140 flower_pot
141 carrots[age=0] carrots[age=1] carrots[age=2] carrots[age=3] carrots[age=4] carrots[age=5] carrots[age=6] carrots[age=7]
142 potatoes[age=0] potatoes[age=1] potatoes[age=2] potatoes[age=3] potatoes[age=4] potatoes[age=5] potatoes[age=6] potatoes[age=7]
143 *oak_button
144 *skeleton_skull
144 *skeleton_wall_skull
145 *anvil *anvil *anvil *anvil *chipped_anvil *chipped_anvil *chipped_anvil *chipped_anvil *damaged_anvil *damaged_anvil *damaged_anvil *damaged_anvil
146 *trapped_chest
147 *light_weighted_pressure_plate
148 *heavy_weighted_pressure_plate
149 *comparator[powered=false]
150 *comparator[powered=true]
151 *daylight_detector[inverted=false]
152 redstone_block
153 nether_quartz_ore
154 *hopper
155 quartz_block chiseled_quartz_block quartz_pillar[axis=y] quartz_pillar[axis=x] quartz_pillar[axis=z]
156 *quartz_stairs
157 *activator_rail
158 *dropper
159 @_terracotta
160 @_stained_glass_pane
161 acacia_leaves dark_oak_leaves
162 acacia_log[axis=y] dark_oak_log[axis=y] - - acacia_log[axis=x] dark_oak_log[axis=x] - - acacia_log[axis=z] dark_oak_log[axis=z] - - acacia_wood dark_oak_wood
163 *acacia_stairs
164 *dark_oak_stairs
165 slime_block
166 barrier
167 *iron_trapdoor
168 prismarine prismarine_bricks dark_prismarine
169 sea_lantern
170 hay_block[axis=y] - - - hay_block[axis=x] - - - hay_block[axis=z]
171 @_carpet
172 terracotta
173 coal_block
174 packed_ice
175 sunflower[half=lower] lilac[half=lower] tall_grass[half=lower] large_fern[half=lower] rose_bush[half=lower] peony[half=lower]
175 *sunflower *lilac *tall_grass *large_fern *rose_bush *peony
176 *white_banner
177 *white_wall_banner
178 *daylight_detector[inverted=true]
179 red_sandstone chiseled_red_sandstone cut_red_sandstone
180 *red_sandstone_stairs
181 red_sandstone_slab[type=double] - - - - - - - smooth_red_sandstone
182 red_sandstone_slab[type=bottom] - - - - - - - red_sandstone_slab[type=top]
183 *spruce_fence_gate
184 *birch_fence_gate
185 *jungle_fence_gate
186 *dark_oak_fence_gate
187 *acacia_fence_gate
188 spruce_fence
189 birch_fence
190 jungle_fence
191 dark_oak_fence
192 acacia_fence
193 *spruce_door
194 *birch_door
195 *jungle_door
196 *acacia_door
197 *dark_oak_door
198 *end_rod
199 chorus_plant
200 *chorus_flower
201 purpur_block
202 purpur_pillar[axis=y] - - - purpur_pillar[axis=x] - - - purpur_pillar[axis=z]
203 *purpur_stairs
204 purpur_slab[type=double]
205 purpur_slab[type=bottom] - - - - - - - purpur_slab[type=top]
206 end_stone_bricks
207 beetroots[age=0] beetroots[age=1] beetroots[age=2] beetroots[age=3]
208 dirt_path
209 end_gateway
210 *repeating_command_block
211 *chain_command_block
212 frosted_ice[age=0] frosted_ice[age=1] frosted_ice[age=2] frosted_ice[age=3]
213 magma_block
214 nether_wart_block
215 red_nether_bricks
216 bone_block[axis=y] - - - bone_block[axis=x] - - - bone_block[axis=z]
217 structure_void
218 *observer
219 *white_shulker_box
220 *orange_shulker_box
221 *magenta_shulker_box
222 *light_blue_shulker_box
223 *yellow_shulker_box
224 *lime_shulker_box
225 *pink_shulker_box
226 *gray_shulker_box
227 *light_gray_shulker_box
228 *cyan_shulker_box
229 *purple_shulker_box
230 *blue_shulker_box
231 *brown_shulker_box
232 *green_shulker_box
233 *red_shulker_box
234 *black_shulker_box
235 *white_glazed_terracotta
236 *orange_glazed_terracotta
237 *magenta_glazed_terracotta
238 *light_blue_glazed_terracotta
239 *yellow_glazed_terracotta
240 *lime_glazed_terracotta
241 *pink_glazed_terracotta
242 *gray_glazed_terracotta
243 *light_gray_glazed_terracotta
244 *cyan_glazed_terracotta
245 *purple_glazed_terracotta
246 *blue_glazed_terracotta
247 *brown_glazed_terracotta
248 *green_glazed_terracotta
249 *red_glazed_terracotta
250 *black_glazed_terracotta
251 @_concrete
252 @_concrete_powder
255 *structure_block
";

const COLORS: [&str; 16] = [
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];

/// The old numbers of the blocks of a server.
#[derive(Clone, Debug)]
pub struct OldNumbers {
    /// Kind and data value of each state.
    numbers: Vec<[i16; 2]>,
    /// The state of each kind (times 16) and data value; [`StateId::KEEP`] where there is none.
    states: Vec<StateId>,
}

impl OldNumbers {
    /// What is said about blocks that had no number, and about data values that are not known.
    pub const NONE: i16 = -1;

    /// The numbers of the blocks in `table`. Blocks the server does not have are left out.
    pub fn new(table: &StateTable) -> Self {
        let mut all = Self {
            numbers: vec![[Self::NONE; 2]; table.states().count()],
            states: vec![StateId::KEEP; 256 * 16],
        };
        for line in NUMBERS.lines() {
            let mut words = line.split(' ');
            let number = words.next().and_then(|word| word.parse::<u8>().ok());
            let Some(number) = number.map(i16::from) else {
                continue;
            };
            let mut data = 0;
            for word in words {
                if let Some(kind) = word.strip_prefix('@') {
                    for color in COLORS {
                        all.add(table, [number, data], &format!("{color}{kind}"));
                        data += 1;
                    }
                    continue;
                }
                all.add(table, [number, data], word);
                data += 1;
            }
        }
        all
    }

    fn add(&mut self, table: &StateTable, [number, data]: [i16; 2], word: &str) {
        let name = word.trim_start_matches('*');
        let known = if name == word { data } else { Self::NONE };
        let (kind, value) = match name.split_once('[') {
            Some((kind, value)) => (kind, value.trim_end_matches(']').split_once('=')),
            None => (name, None),
        };
        let (Some(id), Ok(state)) = (table.find(kind), table.parse(name)) else {
            return;
        };
        let place = usize::try_from(number * 16 + data).ok();
        if let Some(place) = place.and_then(|place| self.states.get_mut(place))
            && *place == StateId::KEEP
        {
            *place = state;
        }
        let block = table.block(id);
        for state in block.states().filter_map(|n| table.state(n)) {
            let matches = value.is_none_or(|(property, value)| {
                let property = block.property(property);
                property.and_then(|p| block.value(state, p)) == Some(value)
            });
            if let Some(numbers) = self.numbers.get_mut(usize::from(state.get()))
                && matches
                && numbers[0] == Self::NONE
            {
                *numbers = [number, known];
            }
        }
    }

    /// Kind and data value of a state, each [`NONE`](Self::NONE) if there is none.
    pub fn of(&self, state: StateId) -> [i16; 2] {
        let numbers = self.numbers.get(usize::from(state.get())).copied();
        numbers.unwrap_or([Self::NONE; 2])
    }

    /// The state for a kind and a data value. A data value the kind did not have counts as 0.
    pub fn state(&self, number: u8, data: u8) -> Option<StateId> {
        let place = |data: u8| usize::from(number) * 16 + usize::from(data);
        let state = |data| self.states.get(place(data)).copied();
        [data.min(15), 0]
            .into_iter()
            .filter_map(state)
            .find(|state| *state != StateId::KEEP)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::state::{DataVersion, StateTableBuilder};
    use crate::common::testing::block_states;

    type Kind<'a> = (&'a str, &'a [(&'a str, &'a [&'a str])]);

    #[test]
    fn blocks_and_old_numbers_lead_to_each_other() {
        let sides: &[&str] = &["north", "east"];
        let kinds: [Kind<'_>; 6] = [
            ("minecraft:air", &[]),
            ("minecraft:red_wool", &[]),
            ("minecraft:oak_log", &[("axis", &["y", "x", "z"])]),
            ("minecraft:oak_stairs", &[("facing", sides)]),
            (
                "minecraft:oak_slab",
                &[("type", &["bottom", "top", "double"])],
            ),
            ("minecraft:new", &[]),
        ];
        let mut builder = StateTableBuilder::new(DataVersion(1));
        let mut first = 0;
        for (name, properties) in kinds {
            let states = block_states(name, &[], properties);
            let id = StateId::new(first).unwrap();
            first += u32::try_from(states.len()).unwrap();
            builder.add_block(name, id, id, states).unwrap();
        }
        let table = builder.finish().unwrap();
        let numbers = OldNumbers::new(&table);
        for (text, number) in [
            ("air", [0, 0]),
            ("red_wool", [35, 14]),
            ("oak_log[axis=x]", [17, 4]),
            ("oak_stairs[facing=east]", [53, -1]),
            ("oak_slab[type=top]", [126, 8]),
            ("oak_slab[type=double]", [125, 0]),
            ("new", [-1, -1]),
        ] {
            assert_eq!(numbers.of(table.parse(text).unwrap()), number, "{text}");
        }
        let text = |number, data| {
            numbers
                .state(number, data)
                .map(|s| table.text(s).to_string())
        };
        assert_eq!(text(35, 14).unwrap(), "minecraft:red_wool");
        assert_eq!(text(53, 3).unwrap(), "minecraft:oak_stairs[facing=north]");
        assert_eq!(text(126, 8).unwrap(), "minecraft:oak_slab[type=top]");
        assert_eq!(text(35, 0), None);
        assert_eq!(text(254, 0), None);
    }
}
