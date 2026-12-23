//! The types of arguments: how a typed text becomes a value, and what can be typed.

use std::fmt::{Debug, Display};
use std::ops::Range;

use souledit_core::common::pos::BlockPos;

use super::caller::Caller;
use super::direction::{Direction, HEADINGS, Heading};
use super::fault::Fault;
use super::message::Message;
use super::suggest::Offers;

/// A type of arguments.
pub trait Kind: Debug + Sync {
    /// What a text becomes.
    type Value;

    /// Reads a text. A fault's place counts from the start of the text.
    fn parse(&self, text: &str, caller: &dyn Caller) -> Result<Self::Value, Fault>;

    /// Offers what can stand here, `offers.typed` being what is there so far.
    fn suggest(&self, caller: &dyn Caller, offers: &mut Offers<'_>);

    /// What can be typed, for the help.
    fn explain(&self) -> Message;

    /// Whether the text looks like this type. An optional argument whose text does not is left
    /// out if a later one takes it.
    fn fits(&self, text: &str, caller: &dyn Caller) -> bool {
        self.parse(text, caller).is_ok()
    }

    /// Whether the type takes the rest of the line when it comes last.
    fn rest(&self) -> Rest {
        Rest::No
    }

    /// Whether `-letter` at the end of a rest belongs to it although the command has such a flag.
    fn keeps_flag(&self, _text: &str, _letter: char) -> bool {
        false
    }
}

/// What a type does with the rest of the line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rest {
    /// Takes one piece only.
    No,
    /// Takes all but the flags at the very end.
    ButFlags,
    /// Takes everything.
    All,
}

/// A type whatever its values are.
pub trait AnyKind: Debug + Sync {
    /// [`Kind::suggest`].
    fn suggest(&self, caller: &dyn Caller, offers: &mut Offers<'_>);
    /// [`Kind::explain`].
    fn explain(&self) -> Message;
    /// [`Kind::fits`].
    fn fits(&self, text: &str, caller: &dyn Caller) -> bool;
    /// [`Kind::rest`].
    fn rest(&self) -> Rest;
    /// [`Kind::keeps_flag`].
    fn keeps_flag(&self, text: &str, letter: char) -> bool;
}

impl<K: Kind> AnyKind for K {
    fn suggest(&self, caller: &dyn Caller, offers: &mut Offers<'_>) {
        Kind::suggest(self, caller, offers);
    }
    fn explain(&self) -> Message {
        Kind::explain(self)
    }
    fn fits(&self, text: &str, caller: &dyn Caller) -> bool {
        Kind::fits(self, text, caller)
    }
    fn rest(&self) -> Rest {
        Kind::rest(self)
    }
    fn keeps_flag(&self, text: &str, letter: char) -> bool {
        Kind::keeps_flag(self, text, letter)
    }
}

/// A whole number between two others, both included.
#[derive(Clone, Copy, Debug)]
pub struct Whole<T>(pub T, pub T);

impl<T> Kind for Whole<T>
where
    T: Copy + Debug + Display + PartialOrd + TryFrom<i64> + Sync,
{
    type Value = T;

    fn parse(&self, text: &str, _: &dyn Caller) -> Result<T, Fault> {
        let digits = text.strip_prefix(['-', '+']).unwrap_or(text);
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return Err(Fault::all(text, Message::new("common.not-whole")));
        }
        let number = text.parse::<i64>().ok().and_then(|n| T::try_from(n).ok());
        within(text, number, self.0, self.1)
    }

    fn suggest(&self, _: &dyn Caller, _: &mut Offers<'_>) {}

    fn explain(&self) -> Message {
        between("common.kind.whole", self.0, self.1)
    }

    fn fits(&self, text: &str, _: &dyn Caller) -> bool {
        let digits = text.strip_prefix(['-', '+']).unwrap_or(text);
        !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
    }
}

/// The number of a page.
pub const PAGE: Whole<usize> = Whole(1, 100_000);

/// A number between two others, both included.
#[derive(Clone, Copy, Debug)]
pub struct Decimal(pub f64, pub f64);

impl Kind for Decimal {
    type Value = f64;

    fn parse(&self, text: &str, _: &dyn Caller) -> Result<f64, Fault> {
        within(text, Some(decimal(text)?), self.0, self.1)
    }

    fn suggest(&self, _: &dyn Caller, _: &mut Offers<'_>) {}

    fn explain(&self) -> Message {
        between("common.kind.decimal", self.0, self.1)
    }

    fn fits(&self, text: &str, _: &dyn Caller) -> bool {
        decimal(text).is_ok()
    }
}

/// The radius of something that has its own limit.
pub const SIZE: Decimal = Decimal(0.0, u32::MAX as f64);

/// Digits with an optional sign and point; no infinity, no exponent.
fn decimal(text: &str) -> Result<f64, Fault> {
    text.parse()
        .ok()
        .filter(|_| {
            text.bytes()
                .all(|b| b.is_ascii_digit() || b"+-.".contains(&b))
        })
        .ok_or_else(|| Fault::all(text, Message::new("common.not-number")))
}

fn within<T: PartialOrd + Display>(
    text: &str,
    number: Option<T>,
    min: T,
    max: T,
) -> Result<T, Fault> {
    match number {
        Some(number) if min <= number && number <= max => Ok(number),
        _ => Err(Fault::all(text, between("common.out-of-range", min, max))),
    }
}

fn between(key: &'static str, min: impl Display, max: impl Display) -> Message {
    Message::new(key).arg(min.to_string()).arg(max.to_string())
}

/// One radius for all `N` axes or one for each: `5` or `5,3`.
#[derive(Clone, Copy, Debug)]
pub struct Radii<const N: usize>;

impl<const N: usize> Kind for Radii<N> {
    type Value = [f64; N];

    fn parse(&self, text: &str, caller: &dyn Caller) -> Result<[f64; N], Fault> {
        let mut radii = [0.0; N];
        let mut count = 0;
        for (at, part) in parts(text) {
            let radius = Kind::parse(&Decimal(0.0, f64::from(u32::MAX)), part, caller)
                .map_err(|fault| Fault::new(at, fault.what))?;
            if let Some(place) = radii.get_mut(count) {
                *place = radius;
            }
            count += 1;
        }
        match count {
            1 => Ok([radii[0]; N]),
            _ if count == N => Ok(radii),
            _ => Err(Fault::all(text, Kind::explain(self))),
        }
    }

    fn suggest(&self, _: &dyn Caller, _: &mut Offers<'_>) {}

    fn explain(&self) -> Message {
        Message::new("common.kind.radii").arg(N)
    }
}

/// The pieces of a list with commas, with their places.
fn parts(text: &str) -> impl Iterator<Item = (Range<usize>, &str)> {
    let mut start = 0;
    text.split(',').map(move |part| {
        let at = start..start + part.len();
        start = at.end + 1;
        (at, part)
    })
}

/// One of some words. The first name of each entry is offered, the others are accepted too.
pub struct Choice<T: 'static>(pub &'static [(&'static [&'static str], T)]);

/// `on` or `off`.
pub const SWITCH: Choice<bool> = Choice(&[(&["on"], true), (&["off"], false)]);

impl<T> Debug for Choice<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.names()).finish()
    }
}

impl<T> Choice<T> {
    fn names(&self) -> impl Iterator<Item = &'static str> {
        self.0
            .iter()
            .filter_map(|(names, _)| names.first().copied())
    }

    fn list(&self) -> String {
        self.names().collect::<Vec<_>>().join(", ")
    }
}

impl<T: Copy + Sync> Kind for Choice<T> {
    type Value = T;

    fn parse(&self, text: &str, _: &dyn Caller) -> Result<T, Fault> {
        self.0
            .iter()
            .find(|(names, _)| names.iter().any(|name| name.eq_ignore_ascii_case(text)))
            .map(|&(_, value)| value)
            .ok_or_else(|| Fault::all(text, Message::new("common.not-in-list").arg(self.list())))
    }

    fn suggest(&self, _: &dyn Caller, offers: &mut Offers<'_>) {
        self.names().for_each(|name| offers.add(name));
    }

    fn explain(&self) -> Message {
        Message::new("common.kind.choice").arg(self.list())
    }
}

/// Any text without spaces, or with them in quotes.
#[derive(Clone, Copy, Debug)]
pub struct Word;

impl Kind for Word {
    type Value = String;

    fn parse(&self, text: &str, _: &dyn Caller) -> Result<String, Fault> {
        Ok(text.to_owned())
    }

    fn suggest(&self, _: &dyn Caller, _: &mut Offers<'_>) {}

    fn explain(&self) -> Message {
        Message::new("common.kind.word")
    }
}

/// The rest of the line, without the flags at its end.
#[derive(Clone, Copy, Debug)]
pub struct Words;

impl Kind for Words {
    type Value = String;

    fn parse(&self, text: &str, _: &dyn Caller) -> Result<String, Fault> {
        Ok(text.to_owned())
    }

    fn suggest(&self, _: &dyn Caller, _: &mut Offers<'_>) {}

    fn explain(&self) -> Message {
        Message::new("common.kind.words")
    }

    fn rest(&self) -> Rest {
        Rest::ButFlags
    }
}

/// Another command with everything behind it.
#[derive(Clone, Copy, Debug)]
pub struct CommandLine;

impl Kind for CommandLine {
    type Value = String;

    fn parse(&self, text: &str, _: &dyn Caller) -> Result<String, Fault> {
        Ok(text.to_owned())
    }

    fn suggest(&self, _: &dyn Caller, _: &mut Offers<'_>) {}

    fn explain(&self) -> Message {
        Message::new("common.kind.command")
    }

    fn rest(&self) -> Rest {
        Rest::All
    }
}

/// Which directions an argument accepts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Diagonals {
    /// The six faces of a block only.
    No,
    /// Also the horizontal diagonals.
    Yes,
}

/// A direction by its name.
#[derive(Clone, Copy, Debug)]
pub struct OneDirection(pub Diagonals);

impl OneDirection {
    fn heading(self, text: &str) -> Result<Heading, Fault> {
        let heading = Heading::named(text)
            .ok_or_else(|| Fault::all(text, Message::new("common.not-direction")))?;
        if heading.is_diagonal() && self.0 == Diagonals::No {
            return Err(Fault::all(text, Message::new("common.no-diagonal")));
        }
        Ok(heading)
    }
}

impl Kind for OneDirection {
    type Value = Direction;

    fn parse(&self, text: &str, caller: &dyn Caller) -> Result<Direction, Fault> {
        self.heading(text)?
            .resolve(caller.view())
            .ok_or_else(|| Fault::all(text, Message::new("common.needs-view")))
    }

    fn suggest(&self, _: &dyn Caller, offers: &mut Offers<'_>) {
        for (names, heading) in HEADINGS {
            if self.0 == Diagonals::Yes || !heading.is_diagonal() {
                offers.add(names[0]);
            }
        }
    }

    fn explain(&self) -> Message {
        Message::new(match self.0 {
            Diagonals::No => "common.kind.direction",
            Diagonals::Yes => "common.kind.direction-diagonal",
        })
    }

    fn fits(&self, text: &str, _: &dyn Caller) -> bool {
        self.heading(text).is_ok()
    }
}

/// Several directions: `north,up`.
#[derive(Clone, Copy, Debug)]
pub struct Directions(pub Diagonals);

impl Kind for Directions {
    type Value = Vec<Direction>;

    fn parse(&self, text: &str, caller: &dyn Caller) -> Result<Vec<Direction>, Fault> {
        parts(text)
            .map(|(at, part)| {
                Kind::parse(&OneDirection(self.0), part, caller)
                    .map_err(|fault| Fault::new(at, fault.what))
            })
            .collect()
    }

    fn suggest(&self, caller: &dyn Caller, offers: &mut Offers<'_>) {
        offers.from(offers.typed.rfind(',').map_or(0, |comma| comma + 1));
        Kind::suggest(&OneDirection(self.0), caller, offers);
    }

    fn explain(&self) -> Message {
        Message::new(match self.0 {
            Diagonals::No => "common.kind.directions",
            Diagonals::Yes => "common.kind.directions-diagonal",
        })
    }

    fn fits(&self, text: &str, _: &dyn Caller) -> bool {
        parts(text).all(|(_, part)| OneDirection(self.0).heading(part).is_ok())
    }
}

/// A distance along the axes: a direction for one block, `x,y,z`, or `^left,up,forward` as the
/// player sees it.
#[derive(Clone, Copy, Debug)]
pub struct Offset;

impl Kind for Offset {
    type Value = [i32; 3];

    fn parse(&self, text: &str, caller: &dyn Caller) -> Result<[i32; 3], Fault> {
        let direction = OneDirection(Diagonals::Yes);
        if direction.heading(text).is_ok() {
            return Kind::parse(&direction, text, caller).map(Direction::step);
        }
        let Some(seen) = text.strip_prefix('^') else {
            return numbers(text, 0, [None; 3], "common.not-offset");
        };
        let [left, up, forward] = numbers(seen, 1, [None; 3], "common.not-offset")?;
        let view = caller
            .view()
            .ok_or_else(|| Fault::all(text, Message::new("common.needs-view")))?;
        let to_left = Direction::compass(view, 3).step();
        let ahead = Direction::compass(view, 0).step();
        Ok([
            sum(to_left[0], left, ahead[0], forward),
            up,
            sum(to_left[2], left, ahead[2], forward),
        ])
    }

    fn suggest(&self, caller: &dyn Caller, offers: &mut Offers<'_>) {
        Kind::suggest(&OneDirection(Diagonals::Yes), caller, offers);
    }

    fn explain(&self) -> Message {
        Message::new("common.kind.offset")
    }

    fn fits(&self, text: &str, _: &dyn Caller) -> bool {
        Heading::named(text).is_some()
            || numbers(
                text.strip_prefix('^').unwrap_or(text),
                0,
                [None; 3],
                "common.not-offset",
            )
            .is_ok()
    }
}

/// `a * x + b * y`, one of `a` and `b` being 0 and the other 1 or -1.
fn sum(a: i32, x: i32, b: i32, y: i32) -> i32 {
    a.saturating_mul(x).saturating_add(b.saturating_mul(y))
}

/// A block: `x,y,z`, where `~` and `~5` count from the sender's block.
#[derive(Clone, Copy, Debug)]
pub struct Coordinates;

impl Kind for Coordinates {
    type Value = BlockPos;

    fn parse(&self, text: &str, caller: &dyn Caller) -> Result<BlockPos, Fault> {
        let from = caller.position();
        let from = from.map_or([None; 3], |p| [p.x, p.y, p.z].map(Some));
        numbers(text, 0, from, "common.not-coordinates").map(|[x, y, z]| BlockPos::new(x, y, z))
    }

    fn suggest(&self, caller: &dyn Caller, offers: &mut Offers<'_>) {
        if let Some(pos) = caller.position() {
            offers.add(&format!("{},{},{}", pos.x, pos.y, pos.z));
            offers.add("~,~,~");
        }
    }

    fn explain(&self) -> Message {
        Message::new("common.kind.coordinates")
    }

    fn fits(&self, text: &str, _: &dyn Caller) -> bool {
        numbers(text, 0, [Some(0); 3], "common.not-coordinates").is_ok()
    }
}

/// Three whole numbers with commas. `~` counts from `from`. `skipped` bytes stand before `text`
/// in what the player typed; `shape` says how it should look.
fn numbers(
    text: &str,
    skipped: usize,
    from: [Option<i32>; 3],
    shape: &'static str,
) -> Result<[i32; 3], Fault> {
    let whole = || Fault::new(0..skipped + text.len(), Message::new(shape));
    if text.split(',').count() != 3 {
        return Err(whole());
    }
    let relative = shape == "common.not-coordinates";
    let mut numbers = [0; 3];
    for (axis, (at, part)) in parts(text).enumerate() {
        let at = at.start + skipped..at.end + skipped;
        let (start, digits) = match part.strip_prefix('~') {
            Some(digits) if relative => match from[axis] {
                Some(start) => (start, digits),
                None => return Err(Fault::new(at, Message::new("common.needs-position"))),
            },
            _ => (0, part),
        };
        let number = if digits.is_empty() && digits.len() < part.len() {
            Some(0)
        } else {
            digits.parse::<i32>().ok()
        };
        numbers[axis] = number
            .and_then(|number| start.checked_add(number))
            .ok_or_else(|| Fault::new(at, Message::new("common.not-whole")))?;
    }
    Ok(numbers)
}

/// A loaded world by its id, with or without `minecraft:`, or by its folder.
#[derive(Clone, Copy, Debug)]
pub struct OneWorld;

impl Kind for OneWorld {
    /// The id of the world.
    type Value = String;

    fn parse(&self, text: &str, caller: &dyn Caller) -> Result<String, Fault> {
        let worlds = caller.worlds();
        let by_id = worlds
            .iter()
            .find(|world| world.id == text || world.id.strip_prefix("minecraft:") == Some(text));
        by_id
            .or_else(|| worlds.iter().find(|world| world.folder == text))
            .map(|world| world.id.clone())
            .ok_or_else(|| Fault::all(text, Message::new("common.unknown-world")))
    }

    fn suggest(&self, caller: &dyn Caller, offers: &mut Offers<'_>) {
        for world in caller.worlds() {
            offers.add(&world.id);
        }
    }

    fn explain(&self) -> Message {
        Message::new("common.kind.world")
    }
}

#[cfg(test)]
mod tests {
    use super::super::caller::View;
    use super::super::testing::Somebody;
    use super::*;

    const HERE: Somebody = Somebody {
        body: Some((
            BlockPos::new(10, 64, -5),
            View {
                yaw: 0.0,
                pitch: 0.0,
            },
        )),
    };
    const CONSOLE: Somebody = Somebody { body: None };

    fn key<T: Debug>(result: Result<T, Fault>) -> (Range<usize>, String) {
        let fault = result.unwrap_err();
        (fault.at, fault.what.render(&|_| None))
    }

    #[test]
    fn numbers_outside_their_range_are_errors() {
        let kind = Whole::<u32>(1, 20);
        assert_eq!(kind.parse("20", &HERE), Ok(20));
        for text in ["0", "21", "-3", "99999999999999999999"] {
            assert_eq!(key(kind.parse(text, &HERE)).1, "common.out-of-range");
        }
        for text in ["", "-", "2.5", "x"] {
            assert_eq!(key(kind.parse(text, &HERE)).1, "common.not-whole");
        }
        assert_eq!(Decimal(0.0, 9.0).parse("4.5", &HERE), Ok(4.5));
        for text in ["inf", "NaN", "1e3", "", "."] {
            assert_eq!(
                key(Decimal(0.0, 9.0).parse(text, &HERE)).1,
                "common.not-number"
            );
        }
    }

    #[test]
    fn one_radius_counts_for_all_axes() {
        assert_eq!(Radii::<2>.parse("5", &HERE), Ok([5.0, 5.0]));
        assert_eq!(Radii::<3>.parse("5,3,7.5", &HERE), Ok([5.0, 3.0, 7.5]));
        assert_eq!(key(Radii::<3>.parse("5,3", &HERE)).1, "common.kind.radii");
        assert_eq!(key(Radii::<2>.parse("5,x", &HERE)).0, 2..3);
        assert_eq!(key(Radii::<2>.parse("5,-1", &HERE)).0, 2..4);
        assert!(Radii::<2>.parse("1,2,3,4,5", &HERE).is_err());
    }

    #[test]
    fn coordinates_count_from_the_sender() {
        assert_eq!(
            Coordinates.parse("1,2,3", &CONSOLE),
            Ok(BlockPos::new(1, 2, 3))
        );
        assert_eq!(
            Coordinates.parse("~,~5,~-5", &HERE),
            Ok(BlockPos::new(10, 69, -10))
        );
        assert_eq!(
            key(Coordinates.parse("1,~,3", &CONSOLE)),
            (2..3, "common.needs-position".into())
        );
        assert_eq!(
            key(Coordinates.parse("1,2,", &HERE)),
            (4..4, "common.not-whole".into())
        );
        assert_eq!(key(Coordinates.parse("~2147483647,0,0", &HERE)).0, 0..11);
        assert!(Coordinates.parse("1,2", &HERE).is_err());
    }

    #[test]
    fn offsets_are_directions_numbers_or_seen_by_the_player() {
        assert_eq!(Offset.parse("ne", &CONSOLE), Ok([1, 0, -1]));
        assert_eq!(Offset.parse("1,-2,3", &CONSOLE), Ok([1, -2, 3]));
        // Facing south: left is east, forward is south.
        assert_eq!(Offset.parse("^2,1,5", &HERE), Ok([2, 1, 5]));
        assert_eq!(key(Offset.parse("^2,x,5", &HERE)).0, 3..4);
        assert_eq!(key(Offset.parse("^2,1,5", &CONSOLE)).1, "common.needs-view");
        assert!(Offset.parse("~,0,0", &HERE).is_err());
    }

    #[test]
    fn directions_name_the_faulty_one() {
        let kind = Directions(Diagonals::No);
        assert_eq!(kind.parse("n,up", &CONSOLE).unwrap().len(), 2);
        assert_eq!(
            key(kind.parse("n,ne", &CONSOLE)),
            (2..4, "common.no-diagonal".into())
        );
        assert_eq!(
            key(kind.parse("n,me", &CONSOLE)),
            (2..4, "common.needs-view".into())
        );
        assert!(Kind::fits(&kind, "n,me", &CONSOLE));
    }

    #[test]
    fn worlds_are_found_by_id_and_folder() {
        for name in ["minecraft:overworld", "overworld", "world"] {
            assert_eq!(OneWorld.parse(name, &HERE).unwrap(), "minecraft:overworld");
        }
        assert_eq!(key(OneWorld.parse("moon", &HERE)).1, "common.unknown-world");
    }
}
