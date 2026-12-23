//! Directions, absolute or as a player sees them.

use super::caller::View;

/// Looking further up or down than this counts as up or down.
const STEEP_DEGREES: f32 = 67.5;

/// One of the six faces of a block or the four horizontal diagonals, as a step along x (east),
/// y (up) and z (south).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Direction([i8; 3]);

/// The compass directions in the order a player turns to the right, from south.
const COMPASS: [Direction; 4] = [
    Direction([0, 0, 1]),
    Direction([-1, 0, 0]),
    Direction([0, 0, -1]),
    Direction([1, 0, 0]),
];

impl Direction {
    /// Up.
    pub const UP: Self = Self([0, 1, 0]);
    /// Down.
    pub const DOWN: Self = Self([0, -1, 0]);

    /// The step to the next block.
    pub fn step(self) -> [i32; 3] {
        self.0.map(i32::from)
    }

    /// Whether it lies between two compass directions.
    pub const fn is_diagonal(self) -> bool {
        self.0[0] != 0 && self.0[2] != 0
    }

    /// The opposite direction.
    #[must_use]
    pub fn opposite(self) -> Self {
        Self(self.0.map(|v| -v))
    }

    /// The compass direction nearest to where a player looks, turned to the right by some
    /// quarters.
    pub fn compass(view: View, quarters: usize) -> Self {
        let turned = (view.yaw + 45.0).rem_euclid(360.0);
        let nearest = [270.0, 180.0, 90.0]
            .iter()
            .position(|&from| turned >= from)
            .map_or(0, |index| 3 - index);
        COMPASS[(nearest + quarters) % 4]
    }

    /// Where a player looks: up, down or the nearest compass direction.
    pub fn ahead(view: View) -> Self {
        if view.pitch < -STEEP_DEGREES {
            Self::UP
        } else if view.pitch > STEEP_DEGREES {
            Self::DOWN
        } else {
            Self::compass(view, 0)
        }
    }
}

/// A direction as typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heading {
    /// The same for everybody.
    Fixed(Direction),
    /// Where the player looks.
    Ahead,
    /// Away from where the player looks.
    Back,
    /// Turned to the right by some quarters.
    Turned(usize),
}

/// Names and short forms of all headings; the diagonals come last.
pub const HEADINGS: [(&[&str], Heading); 14] = [
    (&["north", "n"], Heading::Fixed(COMPASS[2])),
    (&["south", "s"], Heading::Fixed(COMPASS[0])),
    (&["east", "e"], Heading::Fixed(COMPASS[3])),
    (&["west", "w"], Heading::Fixed(COMPASS[1])),
    (&["up", "u"], Heading::Fixed(Direction::UP)),
    (&["down", "d"], Heading::Fixed(Direction::DOWN)),
    (&["forward", "f", "me"], Heading::Ahead),
    (&["back", "b"], Heading::Back),
    (&["left", "l"], Heading::Turned(3)),
    (&["right", "r"], Heading::Turned(1)),
    (&["northeast", "ne"], Heading::Fixed(Direction([1, 0, -1]))),
    (&["northwest", "nw"], Heading::Fixed(Direction([-1, 0, -1]))),
    (&["southeast", "se"], Heading::Fixed(Direction([1, 0, 1]))),
    (&["southwest", "sw"], Heading::Fixed(Direction([-1, 0, 1]))),
];

impl Heading {
    /// The heading of a name, in any case.
    pub fn named(name: &str) -> Option<Self> {
        HEADINGS
            .iter()
            .find(|(names, _)| names.iter().any(|n| n.eq_ignore_ascii_case(name)))
            .map(|&(_, heading)| heading)
    }

    /// Whether it lies between two compass directions.
    pub const fn is_diagonal(self) -> bool {
        matches!(self, Self::Fixed(direction) if direction.is_diagonal())
    }

    /// The direction it means; `None` if that depends on a view and there is none.
    pub fn resolve(self, view: Option<View>) -> Option<Direction> {
        match self {
            Self::Fixed(direction) => Some(direction),
            Self::Ahead => view.map(Direction::ahead),
            Self::Back => view.map(|view| Direction::ahead(view).opposite()),
            Self::Turned(quarters) => view.map(|view| Direction::compass(view, quarters)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(name: &str, yaw: f32, pitch: f32) -> [i32; 3] {
        let heading = Heading::named(name).unwrap();
        heading.resolve(Some(View { yaw, pitch })).unwrap().step()
    }

    #[test]
    fn relative_directions_follow_the_view() {
        assert_eq!(seen("me", 0.0, 0.0), [0, 0, 1]);
        assert_eq!(seen("me", 90.0, 67.0), [-1, 0, 0]);
        assert_eq!(seen("f", -179.0, 0.0), [0, 0, -1]);
        assert_eq!(seen("forward", 280.0, 0.0), [1, 0, 0]);
        assert_eq!(seen("me", 0.0, -68.0), [0, 1, 0]);
        assert_eq!(seen("back", 0.0, -68.0), [0, -1, 0]);
        // Facing south, the left hand points east.
        assert_eq!(seen("left", 0.0, 0.0), [1, 0, 0]);
        assert_eq!(seen("RIGHT", 0.0, 80.0), [-1, 0, 0]);
    }

    #[test]
    fn relative_directions_need_a_view() {
        assert_eq!(Heading::Ahead.resolve(None), None);
        assert!(Heading::named("ne").unwrap().resolve(None).is_some());
    }
}
