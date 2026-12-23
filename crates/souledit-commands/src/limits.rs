//! Limits of what a player may do, by groups.

use soulkit::config::{Entry, Part, Reader, Rule as _, Section, Whole};

/// The largest limit; stands for none.
pub const UNLIMITED: u64 = u64::MAX;

/// The permission that lifts all limits but those of the history.
pub const UNRESTRICTED: &str = "souledit.limit.unrestricted";

/// The size of brushes everybody may have by default; also that of a brush without a size.
pub const DEFAULT_BRUSH_RADIUS: f64 = 6.0;

/// Hold for everybody: nobody looks after what is left on the disk.
const ALWAYS: [Limit; 2] = [Limit::HistoryDays, Limit::HistoryMb];

/// A limit in the file; -1 stands for none.
const RANGE: Whole<i64> = Whole(-1, i64::MAX);

macro_rules! limits {
    ($($(#[doc = $about:literal])* $name:ident $key:literal = $default:literal,)*) => {
        /// Something that is limited.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Limit { $($(#[doc = $about])* $name),* }

        const KEYS: [&str; [$($key),*].len()] = [$($key),*];
        /// The comments in the file.
        const ABOUT: [&str; KEYS.len()] = [$(concat!($($about),*)),*];
        const DEFAULTS: Limits = Limits([$($default),*]);
    };
}

limits! {
    /// Changed blocks of an edit.
    Changes "max-changes" = 10_000_000,
    /// Blocks an edit may look at: the volume of the selection or shape.
    Volume "max-volume" = 50_000_000,
    /// Edits of a player that wait behind the running one.
    Waiting "max-waiting" = 10,
    /// Radius of generation and utility commands.
    Radius "max-radius" = 256,
    /// Size of brushes.
    BrushRadius "max-brush-radius" = 6,
    /// Passes of smoothing.
    Iterations "max-iterations" = 20,
    /// Volume of a clipboard or a loaded schematic.
    Clipboard "max-clipboard" = 50_000_000,
    /// Entities an edit creates.
    Entities "max-entities" = 1_000,
    /// Block entities an edit creates.
    BlockEntities "max-block-entities" = 50_000,
    /// Points of polygon, convex and curve selections.
    Points "max-points" = 20,
    /// Days of history kept per player.
    HistoryDays "max-history-days" = 7,
    /// Megabytes of history kept per player.
    HistoryMb "max-history-mb" = 1_024,
    /// Number of schematics stored per player.
    Schematics "max-schematics" = 200,
    /// Megabytes of schematics stored per player.
    SchematicMb "max-schematic-mb" = 200,
}

/// A value for each [`Limit`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits([u64; KEYS.len()]);

impl Limits {
    /// The value of a limit; [`UNLIMITED`] for none.
    pub const fn get(&self, limit: Limit) -> u64 {
        self.0[limit as usize]
    }

    fn read(&mut self, group: &str, reader: &mut Reader<'_>) {
        for (key, value) in KEYS.iter().zip(&mut self.0) {
            let mut number = written(*value);
            reader.read(&format!("{group}.{key}"), &mut number, &RANGE);
            *value = u64::try_from(number).unwrap_or(UNLIMITED);
        }
    }
}

/// A limit as it stands in the file.
fn written(limit: u64) -> i64 {
    i64::try_from(limit).unwrap_or(-1)
}

/// The limits of all groups.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LimitGroups {
    /// For everybody.
    default: Limits,
    /// More groups, each with its permission.
    groups: Vec<(String, Limits)>,
}

impl Default for LimitGroups {
    fn default() -> Self {
        Self {
            default: DEFAULTS,
            groups: Vec::new(),
        }
    }
}

impl Section for LimitGroups {
    const ABOUT: &'static str = "\
Limits for everybody but operators, who have souledit.limit.unrestricted. Only those of the
history hold for operators and the console too. -1 means no limit.
More groups can be added as [limits.<name>]; a player with the permission souledit.limit.<name>
gets the most generous value of all their groups. What a group does not name comes from here.
";

    /// A table for each group.
    fn read(&mut self, reader: &mut Reader<'_>, path: &str) {
        self.default.read(&format!("{path}.default"), reader);
        for name in reader.tables(path) {
            let mut limits = self.default;
            limits.read(&format!("{path}.{name}"), reader);
            if name != "default" {
                self.groups.push((format!("souledit.limit.{name}"), limits));
            }
        }
    }

    /// Only the group everybody is in: the file that is written has no other.
    fn parts(&self, path: &str) -> Vec<Part> {
        let limits = KEYS.iter().zip(ABOUT).zip(self.default.0);
        let entries = limits
            .map(|((key, about), limit)| Entry::new(key, about, RANGE.write(&written(limit))));
        let path = format!("{path}.default");
        vec![Part::new(&path, Self::ABOUT, entries.collect())]
    }
}

impl LimitGroups {
    /// The most generous limits of all groups for which `may` finds the permission.
    pub fn of(&self, may: impl Fn(&str) -> bool) -> Limits {
        let mut limits = self.default;
        for (_, group) in self.groups.iter().filter(|(node, _)| may(node)) {
            for (value, other) in limits.0.iter_mut().zip(group.0) {
                *value = other.max(*value);
            }
        }
        if may(UNRESTRICTED) {
            let mut lifted = Limits([UNLIMITED; KEYS.len()]);
            for limit in ALWAYS {
                lifted.0[limit as usize] = limits.get(limit);
            }
            return lifted;
        }
        limits
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_most_generous_group_counts() {
        let text = "limits.default.max-radius = 50\nlimits.a.max-radius = 9\nlimits.a.max-points = 30\nlimits.a.max-history-days = 30\nlimits.b.max-changes = -1";
        let mut reader = Reader::new("", text);
        let mut groups = LimitGroups::default();
        groups.read(&mut reader, "limits");
        assert_eq!(reader.finish(), []);

        let values = |granted: &[&str]| {
            let limits = groups.of(|node| granted.contains(&node));
            [Limit::Radius, Limit::Points, Limit::Changes].map(|limit| limits.get(limit))
        };
        assert_eq!(values(&[]), [50, 20, 10_000_000]);
        assert_eq!(values(&["souledit.limit.a"]), [50, 30, 10_000_000]);
        assert_eq!(
            values(&["souledit.limit.a", "souledit.limit.b"]),
            [50, 30, UNLIMITED]
        );
        assert_eq!(values(&[UNRESTRICTED]), [UNLIMITED; 3]);
        let history = |granted: &[&str]| {
            let limits = groups.of(|node| granted.contains(&node));
            [Limit::HistoryDays, Limit::HistoryMb].map(|limit| limits.get(limit))
        };
        assert_eq!(history(&[UNRESTRICTED]), [7, 1_024]);
        assert_eq!(history(&[UNRESTRICTED, "souledit.limit.a"]), [30, 1_024]);
    }

    #[test]
    fn unknown_limits_are_reported() {
        let mut reader = Reader::new("", "limits.a.max-size = 1");
        LimitGroups::default().read(&mut reader, "limits");
        assert_eq!(reader.finish().len(), 1);
    }
}
