//! Quarter turns and mirrors, of directions, offsets and the properties of block states.

use super::table::{Property, StateTable};
use super::{Block, StateId};

/// One of the six sides of a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(missing_docs, reason = "the names say it")]
pub enum Direction {
    Down,
    Up,
    North,
    South,
    West,
    East,
}

/// One of the three axes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(missing_docs, reason = "the names say it")]
pub enum Axis {
    X,
    Y,
    Z,
}

/// Any combination of quarter turns and mirrors: 48 in all.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Turn {
    /// Where east, up and south end up.
    images: [Direction; 3],
}

impl Direction {
    /// All six.
    pub const ALL: [Self; 6] = [
        Self::Down,
        Self::Up,
        Self::North,
        Self::South,
        Self::West,
        Self::East,
    ];

    /// The game's name, such as `north`.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Down => "down",
            Self::Up => "up",
            Self::North => "north",
            Self::South => "south",
            Self::West => "west",
            Self::East => "east",
        }
    }

    /// The direction of the game's name.
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|d| d.name() == name)
    }

    /// The other direction on the same axis.
    #[must_use]
    pub const fn opposite(self) -> Self {
        match self {
            Self::Down => Self::Up,
            Self::Up => Self::Down,
            Self::North => Self::South,
            Self::South => Self::North,
            Self::West => Self::East,
            Self::East => Self::West,
        }
    }

    /// Its axis.
    pub const fn axis(self) -> Axis {
        match self {
            Self::Down | Self::Up => Axis::Y,
            Self::North | Self::South => Axis::Z,
            Self::West | Self::East => Axis::X,
        }
    }

    /// The step to the next block in this direction (x, y, z).
    pub const fn offset(self) -> [i32; 3] {
        match self {
            Self::Down => [0, -1, 0],
            Self::Up => [0, 1, 0],
            Self::North => [0, 0, -1],
            Self::South => [0, 0, 1],
            Self::West => [-1, 0, 0],
            Self::East => [1, 0, 0],
        }
    }

    /// Quarter turns clockwise from south, seen from above.
    const fn quarters_from_south(self) -> Option<u8> {
        match self {
            Self::South => Some(0),
            Self::West => Some(1),
            Self::North => Some(2),
            Self::East => Some(3),
            Self::Down | Self::Up => None,
        }
    }
}

impl Axis {
    const fn name(self) -> &'static str {
        match self {
            Self::X => "x",
            Self::Y => "y",
            Self::Z => "z",
        }
    }

    const fn positive(self) -> Direction {
        match self {
            Self::X => Direction::East,
            Self::Y => Direction::Up,
            Self::Z => Direction::South,
        }
    }
}

impl Turn {
    /// Changes nothing.
    pub const IDENTITY: Self = Self {
        images: [Direction::East, Direction::Up, Direction::South],
    };

    /// `quarters` times 90 degrees, clockwise seen from above (y), from the east (x) or from the
    /// south (z); counter-clockwise if negative.
    pub fn around(axis: Axis, quarters: i32) -> Self {
        let quarter = Self {
            images: match axis {
                Axis::X => [Direction::East, Direction::North, Direction::Up],
                Axis::Y => [Direction::South, Direction::Up, Direction::West],
                Axis::Z => [Direction::Down, Direction::East, Direction::South],
            },
        };
        (0..quarters.rem_euclid(4)).fold(Self::IDENTITY, |turn, _| turn.then(quarter))
    }

    /// Swaps the two directions of an axis.
    pub fn mirror(axis: Axis) -> Self {
        Self {
            images: Self::IDENTITY
                .images
                .map(|d| if d.axis() == axis { d.opposite() } else { d }),
        }
    }

    /// This one, then `next`.
    #[must_use]
    pub fn then(self, next: Self) -> Self {
        Self {
            images: self.images.map(|d| next.direction(d)),
        }
    }

    /// The one that takes this one back.
    #[must_use]
    pub fn inverse(self) -> Self {
        Self {
            images: Self::IDENTITY.images.map(|to| {
                let from = Direction::ALL
                    .into_iter()
                    .find(|&d| self.direction(d) == to);
                from.unwrap_or(to)
            }),
        }
    }

    /// Where a direction ends up.
    pub const fn direction(self, from: Direction) -> Direction {
        let [east, up, south] = self.images;
        match from {
            Direction::East => east,
            Direction::Up => up,
            Direction::South => south,
            Direction::West => east.opposite(),
            Direction::Down => up.opposite(),
            Direction::North => south.opposite(),
        }
    }

    /// Where an offset (x, y, z) from the centre ends up.
    pub fn offset(self, from: [i32; 3]) -> [i32; 3] {
        let mut to = [0_i32; 3];
        for (length, image) in from.into_iter().zip(self.images) {
            for (sum, step) in to.iter_mut().zip(image.offset()) {
                *sum = sum.wrapping_add(length.wrapping_mul(step));
            }
        }
        to
    }

    /// Where east, up and south end up, from which [`from_images`](Self::from_images) makes it
    /// again.
    pub const fn images(self) -> [Direction; 3] {
        self.images
    }

    /// The one that brings east, up and south there. `None` if two of them share an axis.
    pub fn from_images(images: [Direction; 3]) -> Option<Self> {
        let [east, up, south] = images.map(Direction::axis);
        (east != up && up != south && east != south).then_some(Self { images })
    }

    /// Where a point ends up that is so far (x, y, z) from the centre.
    pub fn vector(self, from: [f64; 3]) -> [f64; 3] {
        let mut to = [0.0; 3];
        for (length, image) in from.into_iter().zip(self.images) {
            for (sum, step) in to.iter_mut().zip(image.offset()) {
                *sum += length * f64::from(step);
            }
        }
        to
    }

    /// Where somebody looks after the turn who looked at yaw and pitch, in the game's degrees.
    pub fn view(self, [yaw, pitch]: [f32; 2]) -> [f32; 2] {
        let south = self.direction(Direction::South).quarters_from_south();
        if let (Axis::Y, Some(quarters)) = (self.direction(Direction::Up).axis(), south) {
            let yaw = if self.swaps_sides() { -yaw } else { yaw };
            let pitch = if self.swaps_ends() { -pitch } else { pitch };
            return [(f32::from(quarters) * 90.0 + yaw) % 360.0, pitch];
        }
        let (yaw, pitch) = (f64::from(yaw).to_radians(), f64::from(pitch).to_radians());
        let from = [
            -yaw.sin() * pitch.cos(),
            -pitch.sin(),
            yaw.cos() * pitch.cos(),
        ];
        let [x, y, z] = self.vector(from);
        #[allow(clippy::cast_possible_truncation, reason = "degrees of a circle")]
        [(-x).atan2(z), -y.clamp(-1.0, 1.0).asin()].map(|angle| angle.to_degrees() as f32)
    }

    /// Whether top and bottom change places.
    fn swaps_ends(self) -> bool {
        self.direction(Direction::Up) == Direction::Down
    }

    /// Whether left and right change places for somebody who looks at the block upright.
    fn swaps_sides(self) -> bool {
        let quarters = |d| self.direction(d).quarters_from_south();
        match (quarters(Direction::South), quarters(Direction::West)) {
            (Some(south), Some(west)) => west != (south + 1) % 4,
            _ => false,
        }
    }
}

impl StateTable {
    /// The state a block has after `turn`. Properties that cannot express the new direction keep
    /// their value. Compares names, so ask once per state of a palette and not per block.
    pub fn turned(&self, state: StateId, turn: Turn) -> StateId {
        let Some(block) = self.block_of(state).filter(|_| turn != Turn::IDENTITY) else {
            return state;
        };
        block.properties().iter().fold(state, |turned, property| {
            turned_value(block, property, state, turn)
                .and_then(|value| block.with(turned, property, &value))
                .unwrap_or(turned)
        })
    }
}

/// The value `property` has after the turn, `None` if it stays. The value may be one that the
/// property does not know.
fn turned_value(block: &Block, property: &Property, state: StateId, turn: Turn) -> Option<String> {
    let value = block.value(state, property)?;
    let direction = |name: &str| Some(turn.direction(Direction::parse(name)?).name());

    // One property per side, as fences, walls, vines and redstone have them.
    if let Some(side) = Direction::parse(property.name()) {
        let from = block.property(turn.inverse().direction(side).name())?;
        return block.value(state, from).map(str::to_owned);
    }
    match property.name() {
        "facing" | "vertical_direction" => direction(value).map(str::to_owned),
        "axis" => {
            let axis = [Axis::X, Axis::Y, Axis::Z]
                .into_iter()
                .find(|axis| axis.name() == value)?;
            Some(turn.direction(axis.positive()).axis().name().to_owned())
        }
        // Sixteen steps clockwise from south.
        "rotation" => {
            let steps: u8 = value.parse().ok().filter(|&steps| steps < 16)?;
            let start = turn.direction(Direction::South).quarters_from_south()? * 4;
            turn.direction(Direction::West).quarters_from_south()?;
            let steps = if turn.swaps_sides() {
                16 - steps
            } else {
                steps
            };
            Some(((start + steps) % 16).to_string())
        }
        // Rails name one or two directions, `orientation` two of which the first is the front.
        "shape" | "orientation" if value.contains('_') && direction_pair(value).is_some() => {
            let (one, two) = direction_pair(value)?;
            let (one, two) = (direction(one).unwrap_or(one), direction(two)?);
            let turned = format!("{one}_{two}");
            if property.name() == "shape" && !property.values().any(|v| *v == turned) {
                return Some(format!("{two}_{one}"));
            }
            Some(turned)
        }
        "hanging" if turn.swaps_ends() => Some((value != "true").to_string()),
        "half" | "type" | "face" | "attachment" | "hinge" | "shape" | "side_chain" => {
            let ends = [("top", "bottom"), ("upper", "lower"), ("floor", "ceiling")];
            let swapped = if turn.swaps_ends() {
                ends.iter().find_map(|&(a, b)| match value {
                    _ if value == a => Some(b.to_owned()),
                    _ if value == b => Some(a.to_owned()),
                    _ => None,
                })
            } else {
                None
            };
            swapped.or_else(|| {
                let turned = turn.swaps_sides();
                if turned && value.ends_with("left") {
                    Some(value.replace("left", "right"))
                } else if turned && value.ends_with("right") {
                    Some(value.replace("right", "left"))
                } else {
                    None
                }
            })
        }
        _ => None,
    }
}

/// The parts of `north_south`, `ascending_east` and `down_west`.
fn direction_pair(value: &str) -> Option<(&str, &str)> {
    let (one, two) = value.split_once('_')?;
    let known = one == "ascending" || Direction::parse(one).is_some();
    (known && Direction::parse(two).is_some()).then_some((one, two))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::state::{DataVersion, StateTableBuilder};
    use crate::common::testing::block_states;

    type TestBlock<'a> = (&'a str, &'a [(&'a str, &'a [&'a str])]);

    /// A table of blocks given as name and properties.
    fn table(blocks: &[TestBlock]) -> StateTable {
        let mut builder = StateTableBuilder::new(DataVersion(1));
        let mut first = 0;
        for (name, properties) in blocks {
            let states = block_states(name, &[], properties);
            let id = StateId::new(first).unwrap();
            first += u32::try_from(states.len()).unwrap();
            builder.add_block(name, id, id, states).unwrap();
        }
        builder.finish().unwrap()
    }

    const SIDES: &[&str] = &["north", "south", "west", "east"];
    const BOOL: &[&str] = &["true", "false"];
    const RAIL: &[&str] = &[
        "north_south",
        "east_west",
        "ascending_east",
        "ascending_west",
        "ascending_north",
        "ascending_south",
        "south_east",
        "south_west",
        "north_west",
        "north_east",
    ];
    const STEPS: &[&str] = &[
        "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15",
    ];

    fn check(table: &StateTable, turn: Turn, cases: &[(&str, &str)]) {
        for (from, to) in cases {
            let turned = table.turned(table.parse(from).unwrap(), turn);
            assert_eq!(
                turned,
                table.parse(to).unwrap(),
                "{from} became {}",
                table.text(turned)
            );
        }
    }

    fn building_blocks() -> StateTable {
        let stairs: &[(&str, &[&str])] = &[
            ("facing", SIDES),
            ("half", &["top", "bottom"]),
            (
                "shape",
                &[
                    "straight",
                    "inner_left",
                    "inner_right",
                    "outer_left",
                    "outer_right",
                ],
            ),
        ];
        table(&[
            ("a:stairs", stairs),
            ("a:rail", &[("shape", RAIL)]),
            ("a:sign", &[("rotation", STEPS)]),
            ("a:log", &[("axis", &["x", "y", "z"])]),
            ("a:portal", &[("axis", &["x", "z"])]),
            (
                "a:fence",
                &[
                    ("east", BOOL),
                    ("north", BOOL),
                    ("south", BOOL),
                    ("west", BOOL),
                ],
            ),
            (
                "a:door",
                &[
                    ("facing", SIDES),
                    ("half", &["upper", "lower"]),
                    ("hinge", &["left", "right"]),
                ],
            ),
            ("a:slab", &[("type", &["top", "bottom", "double"])]),
            ("a:lantern", &[("hanging", BOOL)]),
            (
                "a:crafter",
                &[(
                    "orientation",
                    &["down_east", "down_north", "up_east", "north_up", "east_up"],
                )],
            ),
        ])
    }

    #[test]
    fn a_quarter_turn_goes_clockwise_seen_from_above() {
        check(
            &building_blocks(),
            Turn::around(Axis::Y, 1),
            &[
                (
                    "a:stairs[facing=north,shape=inner_left]",
                    "a:stairs[facing=east,shape=inner_left]",
                ),
                (
                    "a:rail[shape=ascending_east]",
                    "a:rail[shape=ascending_south]",
                ),
                ("a:rail[shape=north_south]", "a:rail[shape=east_west]"),
                ("a:rail[shape=south_east]", "a:rail[shape=south_west]"),
                ("a:sign[rotation=13]", "a:sign[rotation=1]"),
                ("a:log[axis=x]", "a:log[axis=z]"),
                (
                    "a:fence[north=true,east=false,south=false,west=false]",
                    "a:fence[north=false,east=true,south=false,west=false]",
                ),
                (
                    "a:crafter[orientation=down_north]",
                    "a:crafter[orientation=down_east]",
                ),
                (
                    "a:crafter[orientation=north_up]",
                    "a:crafter[orientation=east_up]",
                ),
                ("a:slab[type=top]", "a:slab[type=top]"),
            ],
        );
    }

    #[test]
    fn a_mirror_swaps_left_and_right() {
        check(
            &building_blocks(),
            Turn::mirror(Axis::X),
            &[
                (
                    "a:stairs[facing=east,shape=outer_left]",
                    "a:stairs[facing=west,shape=outer_right]",
                ),
                (
                    "a:stairs[facing=north,shape=inner_right]",
                    "a:stairs[facing=north,shape=inner_left]",
                ),
                (
                    "a:door[facing=south,hinge=left]",
                    "a:door[facing=south,hinge=right]",
                ),
                ("a:sign[rotation=3]", "a:sign[rotation=13]"),
                ("a:sign[rotation=0]", "a:sign[rotation=0]"),
                ("a:rail[shape=north_west]", "a:rail[shape=north_east]"),
            ],
        );
        check(
            &building_blocks(),
            Turn::mirror(Axis::Z),
            &[("a:sign[rotation=3]", "a:sign[rotation=5]")],
        );
    }

    #[test]
    fn turning_upside_down_swaps_top_and_bottom() {
        check(
            &building_blocks(),
            Turn::mirror(Axis::Y),
            &[
                (
                    "a:stairs[half=top,facing=west]",
                    "a:stairs[half=bottom,facing=west]",
                ),
                (
                    "a:door[half=upper,hinge=left]",
                    "a:door[half=lower,hinge=left]",
                ),
                ("a:slab[type=double]", "a:slab[type=double]"),
                ("a:lantern[hanging=true]", "a:lantern[hanging=false]"),
            ],
        );
        // Half a turn around the x axis also swaps north and south, so it is no mirror.
        check(
            &building_blocks(),
            Turn::around(Axis::X, 2),
            &[(
                "a:stairs[half=top,facing=north]",
                "a:stairs[half=bottom,facing=south]",
            )],
        );
    }

    #[test]
    fn what_a_block_cannot_express_stays() {
        check(
            &building_blocks(),
            Turn::around(Axis::X, 1),
            &[
                ("a:log[axis=y]", "a:log[axis=z]"),
                ("a:portal[axis=z]", "a:portal[axis=z]"),
                ("a:sign[rotation=5]", "a:sign[rotation=5]"),
                ("a:rail[shape=north_south]", "a:rail[shape=north_south]"),
                ("a:stairs[facing=east]", "a:stairs[facing=east]"),
                ("a:stairs[facing=north]", "a:stairs[facing=north]"),
            ],
        );
    }

    #[test]
    fn every_turn_is_taken_back_by_its_inverse() {
        let table = building_blocks();
        for quarters in 0..4 {
            for mirror in [Turn::IDENTITY, Turn::mirror(Axis::X), Turn::mirror(Axis::Y)] {
                let turn = Turn::around(Axis::Y, quarters).then(mirror);
                assert_eq!(turn.then(turn.inverse()), Turn::IDENTITY);
                assert_eq!(turn.inverse().offset(turn.offset([1, 2, 3])), [1, 2, 3]);
                for state in table.states() {
                    // This crafter lacks most orientations, unlike the game's.
                    if table.text(state).to_string().starts_with("a:crafter") {
                        continue;
                    }
                    let back = table.turned(table.turned(state, turn), turn.inverse());
                    assert_eq!(back, state, "{} by {turn:?}", table.text(state));
                }
            }
        }
    }

    #[test]
    fn turns_around_x_and_z_go_clockwise_seen_from_east_and_south() {
        use Direction::{Down, East, North, South, Up, West};
        let around = |axis, from| Turn::around(axis, 1).direction(from);
        assert_eq!(
            [Up, North, Down, South].map(|d| around(Axis::X, d)),
            [North, Down, South, Up]
        );
        assert_eq!(
            [Up, East, Down, West].map(|d| around(Axis::Z, d)),
            [East, Down, West, Up]
        );
    }
}
