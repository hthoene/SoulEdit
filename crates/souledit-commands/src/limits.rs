//! Limits of what a player may do, by groups.

use crate::common::config::Reader;

/// The largest limit; stands for none.
pub const UNLIMITED: u64 = u64::MAX;

/// The permission that lifts all limits but [`ALWAYS`].
pub const UNRESTRICTED: &str = "souledit.limit.unrestricted";

/// The size of brushes everybody may have by default; also that of a brush without a size.
pub const DEFAULT_BRUSH_RADIUS: f64 = 6.0;

/// Hold for everybody: nobody looks after what is left on the disk.
const ALWAYS: [Limit; 2] = [Limit::HistoryDays, Limit::HistoryMb];

macro_rules! limits {
    ($($(#[$meta:meta])* $name:ident $key:literal = $default:literal,)*) => {
        /// Something that is limited.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Limit { $($(#[$meta])* $name),* }

        const KEYS: [&str; [$($key),*].len()] = [$($key),*];
        const DEFAULTS: Limits = Limits([$($default),*]);
    };
}

limits! {
    /// Changed positions per edit.
    Changes "max-changes" = 10_000_000,
    /// Positions an edit may look at.
    Volume "max-volume" = 50_000_000,
    /// Edits of a session that wait behind the running one.
    Waiting "max-waiting" = 10,
    /// Radii of generation and utility commands.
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
    /// Days that history is kept.
    HistoryDays "max-history-days" = 7,
    /// Megabytes of history kept per player.
    HistoryMb "max-history-mb" = 1_024,
    /// Stored schematics per player.
    Schematics "max-schematics" = 200,
    /// Megabytes of stored schematics per player.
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
            let mut number = i64::try_from(*value).unwrap_or(-1);
            reader.whole(&format!("limits.{group}.{key}"), &mut number, -1..=i64::MAX);
            *value = u64::try_from(number).unwrap_or(UNLIMITED);
        }
    }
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

impl LimitGroups {
    /// Reads the tables `limits.<group>`.
    pub fn read(&mut self, reader: &mut Reader<'_>) {
        self.default.read("default", reader);
        for name in reader.tables("limits") {
            let mut limits = self.default;
            limits.read(&name, reader);
            if name != "default" {
                self.groups.push((format!("souledit.limit.{name}"), limits));
            }
        }
    }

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
        groups.read(&mut reader);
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
        LimitGroups::default().read(&mut reader);
        assert_eq!(reader.finish().len(), 1);
    }
}
