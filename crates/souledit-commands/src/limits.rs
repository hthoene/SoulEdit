//! Limits of what a player may do, by groups.

use soulkit::config::{Entry, Mark, Marks, Part, Reader, Rule as _, Section, Whole};

/// The largest limit; stands for none.
pub const UNLIMITED: u64 = u64::MAX;

/// The permission that lifts all limits but those of the history.
pub const UNRESTRICTED: &str = "souledit.limit.unrestricted";

/// The size of brushes everybody may have by default; also that of a brush without a size.
pub const DEFAULT_BRUSH_RADIUS: f64 = 6.0;

/// What the permission of a group begins with.
const NODE: &str = "souledit.limit.";

/// Hold for everybody: nobody looks after what is left on the disk.
const ALWAYS: [Limit; 2] = [Limit::HistoryDays, Limit::HistoryMb];

/// A limit in the file; -1 stands for none.
const RANGE: Whole<i64> = Whole(-1, i64::MAX);

macro_rules! limits {
    ($($(#[doc = $about:literal])* $name:ident $key:literal $text:literal = $default:literal,)*) => {
        /// Something that is limited.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Limit { $($(#[doc = $about])* $name),* }

        impl Limit {
            /// All of them with the text that tells a player the value.
            pub const ALL: &[(Self, &str)] = &[$((Self::$name, $text)),*];
        }

        const KEYS: [&str; [$($key),*].len()] = [$($key),*];
        /// The comments in the file.
        const ABOUT: [&str; KEYS.len()] = [$(concat!($($about),*)),*];
        const DEFAULTS: Limits = Limits([$($default),*]);
    };
}

limits! {
    /// Changed blocks of an edit.
    Changes "max-changes" "general.limits.changes" = 10_000_000,
    /// Blocks an edit may look at: the volume of the selection or shape.
    Volume "max-volume" "general.limits.volume" = 50_000_000,
    /// Edits of a player that wait behind the running one.
    Waiting "max-waiting" "general.limits.waiting" = 10,
    /// Radius of generation and utility commands.
    Radius "max-radius" "general.limits.radius" = 256,
    /// Size of brushes.
    BrushRadius "max-brush-radius" "general.limits.brush-radius" = 6,
    /// Passes of smoothing.
    Iterations "max-iterations" "general.limits.iterations" = 20,
    /// Volume of a clipboard or a loaded schematic.
    Clipboard "max-clipboard" "general.limits.clipboard" = 50_000_000,
    /// Clipboards that /schem loadall fills at once.
    Clipboards "max-clipboards" "general.limits.clipboards" = 100,
    /// Entities an edit creates.
    Entities "max-entities" "general.limits.entities" = 1_000,
    /// Block entities an edit creates.
    BlockEntities "max-block-entities" "general.limits.block-entities" = 50_000,
    /// Points of polygon, convex and curve selections.
    Points "max-points" "general.limits.points" = 20,
    /// Chunks that /delchunks deletes at once.
    DeletedChunks "max-delete-chunks" "general.limits.delete-chunks" = 1_000,
    /// Days of history kept per player.
    HistoryDays "max-history-days" "general.limits.history-days" = 7,
    /// Megabytes of history kept per player.
    HistoryMb "max-history-mb" "general.limits.history-mb" = 1_024,
    /// Number of schematics stored per player.
    Schematics "max-schematics" "general.limits.schematics" = 200,
    /// Megabytes of schematics stored per player.
    SchematicMb "max-schematic-mb" "general.limits.schematic-mb" = 200,
}

impl Limit {
    /// The names of all limits for placeholders, such as `brush_radius` for `max-brush-radius`.
    pub fn short_names() -> impl Iterator<Item = String> {
        KEYS.iter()
            .map(|key| key.trim_start_matches("max-").replace('-', "_"))
    }

    /// The limit with this short name.
    pub fn by_short_name(name: &str) -> Option<Self> {
        let at = Self::short_names().position(|known| known == name)?;
        Self::ALL.get(at).map(|&(limit, _)| limit)
    }
}

/// A value for each [`Limit`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits([u64; KEYS.len()]);

impl Limits {
    /// The value of a limit; [`UNLIMITED`] for none.
    pub const fn get(&self, limit: Limit) -> u64 {
        self.0[limit as usize]
    }

    /// The more generous value of each.
    fn or(mut self, other: Self) -> Self {
        for (value, other) in self.0.iter_mut().zip(other.0) {
            *value = other.max(*value);
        }
        self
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
More groups can be added as [limits.<name>]. A player with the permission souledit.limit.<name>
has the limits of that group instead of these, stricter ones too, and with several groups the
most generous value of them. What a group does not name comes from here. //limits [player] shows
what holds for a player.
";

    /// A table for each group.
    fn read(&mut self, reader: &mut Reader<'_>, path: &str) {
        self.default.read(&format!("{path}.default"), reader);
        for name in reader.tables(path) {
            if UNRESTRICTED.strip_prefix(NODE) == Some(&name) {
                // Its permission lifts all limits, so what is in it is reported as unknown.
                continue;
            }
            let mut limits = self.default;
            limits.read(&format!("{path}.{name}"), reader);
            if name != "default" {
                self.groups.push((format!("{NODE}{name}"), limits));
            }
        }
    }

    /// Only the group everybody is in: the file that is written has no other.
    fn parts(&self, path: &str) -> Vec<Part> {
        let limits = KEYS.iter().zip(ABOUT).zip(self.default.0);
        let entries = limits.map(|((key, about), limit)| {
            let mut marks = Marks::of(Mark::Careful);
            marks.none = Some(RANGE.write(&-1));
            Entry::new(key, about, RANGE.write(&written(limit)))
                .with_shape(RANGE.shape())
                .with_marks(marks)
        });
        let path = format!("{path}.default");
        vec![Part::new(&path, Self::ABOUT, entries.collect())]
    }
}

impl LimitGroups {
    /// The most generous limits of the groups for which `may` finds the permission; those for
    /// everybody count for players without a group.
    pub fn of(&self, may: impl Fn(&str) -> bool) -> Limits {
        let is_unrestricted = may(UNRESTRICTED);
        let own = self.groups.iter().filter(|(node, _)| may(node));
        // Whoever may do everything has the permission of a stricter group as well.
        let everybody = is_unrestricted.then_some(self.default);
        let all = everybody.into_iter().chain(own.map(|(_, group)| *group));
        let limits = all.reduce(Limits::or).unwrap_or(self.default);
        if is_unrestricted {
            let mut lifted = Limits([UNLIMITED; KEYS.len()]);
            for limit in ALWAYS {
                lifted.0[limit as usize] = limits.get(limit);
            }
            return lifted;
        }
        limits
    }

    /// The strictest value that a limit has in any group.
    pub fn least(&self, limit: Limit) -> u64 {
        let groups = self.groups.iter().map(|(_, group)| group);
        let all = groups.chain([&self.default]);
        all.map(|limits| limits.get(limit)).min().unwrap_or(0)
    }

    /// The most generous value that a limit has in any group.
    pub fn most(&self, limit: Limit) -> u64 {
        let groups = self.groups.iter().map(|(_, group)| group);
        let all = groups.chain([&self.default]);
        all.map(|limits| limits.get(limit))
            .max()
            .unwrap_or(UNLIMITED)
    }

    /// How many groups an admin has added.
    pub const fn count(&self) -> usize {
        self.groups.len()
    }

    /// The names of the groups [`of`](Self::of) goes by.
    pub fn names(&self, may: impl Fn(&str) -> bool) -> Vec<&str> {
        let own = self.groups.iter().filter(|(node, _)| may(node));
        let mut names: Vec<_> = own
            .filter_map(|(node, _)| node.strip_prefix(NODE))
            .collect();
        if names.is_empty() {
            names.push("default");
        }
        names
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_groups_replace_the_default_and_the_most_generous_counts() {
        let text = "limits.default.max-radius = 50\nlimits.a.max-radius = 9\nlimits.a.max-points = 30\nlimits.a.max-history-days = 30\nlimits.b.max-changes = -1\nlimits.c.max-history-days = 1";
        let mut reader = Reader::new("", text);
        let mut groups = LimitGroups::default();
        groups.read(&mut reader, "limits");
        assert_eq!(reader.finish(), []);

        let values = |granted: &[&str]| {
            let limits = groups.of(|node| granted.contains(&node));
            [Limit::Radius, Limit::Points, Limit::Changes].map(|limit| limits.get(limit))
        };
        assert_eq!(values(&[]), [50, 20, 10_000_000]);
        // A group can be stricter than the limits for everybody.
        assert_eq!(values(&["souledit.limit.a"]), [9, 30, 10_000_000]);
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
        assert_eq!(history(&[UNRESTRICTED, "souledit.limit.c"]), [7, 1_024]);
        assert_eq!(history(&["souledit.limit.c"]), [1, 1_024]);
        assert_eq!(groups.names(|_| false), ["default"]);
        assert_eq!(groups.names(|node| node == "souledit.limit.a"), ["a"]);
    }

    #[test]
    fn unknown_limits_are_reported() {
        let text = "limits.a.max-size = 1\nlimits.unrestricted.max-radius = 1";
        let mut reader = Reader::new("", text);
        LimitGroups::default().read(&mut reader, "limits");
        assert_eq!(reader.finish().len(), 2);
    }
}
