//! Limits of what a player may do, by groups.

use soulkit::config::{Entry, Mark, Marks, Named, Part, Reader, Rule as _, Section, Whole};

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
    ($(
        $(#[doc = $about:literal])*
        $name:ident $key:literal $text:literal = $default:literal, $title:literal $unit:literal;
    )*) => {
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
        /// The title of each for a panel, and what it counts if the title does not say so.
        const LOOKS: [(&str, &str); KEYS.len()] = [$(($title, $unit)),*];
        const DEFAULTS: Limits = Limits([$($default),*]);
    };
}

limits! {
    /// Changed blocks of an edit.
    Changes "max-changes" "general.limits.changes" = 10_000_000, "Changed blocks" "blocks";
    /// Blocks an edit may look at: the volume of the selection or shape.
    Volume "max-volume" "general.limits.volume" = 50_000_000, "Blocks looked at" "blocks";
    /// Edits of a player that wait behind the running one.
    Waiting "max-waiting" "general.limits.waiting" = 10, "Waiting edits" "";
    /// Radius of generation and utility commands.
    Radius "max-radius" "general.limits.radius" = 256, "Radius" "blocks";
    /// Size of brushes.
    BrushRadius "max-brush-radius" "general.limits.brush-radius" = 6, "Brush size" "blocks";
    /// Passes of smoothing.
    Iterations "max-iterations" "general.limits.iterations" = 20, "Passes of smoothing" "";
    /// Volume of a clipboard or a loaded schematic.
    Clipboard "max-clipboard" "general.limits.clipboard" = 50_000_000, "Clipboard" "blocks";
    /// Clipboards that /schem loadall fills at once.
    Clipboards "max-clipboards" "general.limits.clipboards" = 100, "Clipboards at once" "";
    /// Entities an edit creates.
    Entities "max-entities" "general.limits.entities" = 1_000, "Entities" "";
    /// Block entities an edit creates.
    BlockEntities "max-block-entities" "general.limits.block-entities" = 50_000, "Block entities" "";
    /// Points of polygon, convex and curve selections.
    Points "max-points" "general.limits.points" = 20, "Points of a selection" "";
    /// Chunks that /delchunks deletes at once.
    DeletedChunks "max-delete-chunks" "general.limits.delete-chunks" = 1_000, "Deleted chunks" "chunks";
    /// Chunks that //regen generates at once.
    RegenChunks "max-regen-chunks" "general.limits.regen-chunks" = 4_096, "Regenerated chunks" "chunks";
    /// Days of history kept per player.
    HistoryDays "max-history-days" "general.limits.history-days" = 7, "History kept" "days";
    /// Megabytes of history kept per player.
    HistoryMb "max-history-mb" "general.limits.history-mb" = 1_024, "History on disk" "MB";
    /// Number of schematics stored per player.
    Schematics "max-schematics" "general.limits.schematics" = 200, "Schematics" "";
    /// Megabytes of schematics stored per player.
    SchematicMb "max-schematic-mb" "general.limits.schematic-mb" = 200, "Schematics on disk" "MB";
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
}

impl Default for Limits {
    fn default() -> Self {
        DEFAULTS
    }
}

impl Section for Limits {
    const ABOUT: &'static str = "\
Limits for everybody but operators, who have souledit.limit.unrestricted. Only those of the
history hold for operators and the console too. -1 means no limit.
More groups can be added as [limits.<name>]. A player with the permission souledit.limit.<name>
has the limits of that group instead of these, stricter ones too, and with several groups the
most generous value of them. What a group does not name comes from here. //limits [player] shows
what holds for a player.
";

    fn read(&mut self, reader: &mut Reader<'_>, path: &str) {
        let dot = if path.is_empty() { "" } else { "." };
        for (key, value) in KEYS.iter().zip(&mut self.0) {
            let mut number = written(*value);
            reader.read(&format!("{path}{dot}{key}"), &mut number, &RANGE);
            *value = u64::try_from(number).unwrap_or(UNLIMITED);
        }
    }

    fn parts(&self, path: &str) -> Vec<Part> {
        let limits = KEYS.iter().zip(LOOKS).zip(ABOUT).zip(self.0);
        let entries = limits.map(|(((key, (title, unit)), about), limit)| {
            let mut marks = Marks::of(Mark::Careful).title(title);
            if !unit.is_empty() {
                marks = marks.unit(unit);
            }
            marks.none = Some(RANGE.write(&-1));
            Entry::new(key, about, RANGE.write(&written(limit)))
                .with_shape(RANGE.shape())
                .with_marks(marks)
        });
        vec![Part::new(path, Self::ABOUT, entries.collect())]
    }
}

/// A limit as it stands in the file.
fn written(limit: u64) -> i64 {
    i64::try_from(limit).unwrap_or(-1)
}

/// The names in `[limits]` that are no groups.
const NO_GROUPS: [&str; 2] = ["default", "unrestricted"];

/// The limits of all groups.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LimitGroups {
    /// Above those for everybody, each with its permission.
    pub groups: Named<Limits>,
}

impl Section for LimitGroups {
    const ABOUT: &'static str = Limits::ABOUT;

    /// A table for each group.
    fn read(&mut self, reader: &mut Reader<'_>, path: &str) {
        let mut default = *self.groups.base();
        default.read(reader, &format!("{path}.default"));
        self.groups.fall_back_on(&default);
        // The permission `unrestricted` lifts all limits, so what is in such a table is reported as
        // unknown.
        self.groups.read_beside(reader, path, &NO_GROUPS);
    }

    /// The file that is written first has only the group everybody is in.
    fn parts(&self, path: &str) -> Vec<Part> {
        let mut parts = self.groups.base().parts(&format!("{path}.default"));
        parts.extend(self.groups.parts(path));
        parts
    }
}

/// Whether a group can be called this: its name is the end of a permission.
pub fn check_group(name: &str) -> Result<(), String> {
    let is_letter = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || "_-".contains(c);
    if NO_GROUPS.contains(&name) {
        return Err(format!("{name} is no group"));
    }
    if name.is_empty() || !name.chars().all(is_letter) {
        return Err("a group has a name of a-z, 0-9, _ and -".to_owned());
    }
    Ok(())
}

/// The permission of a group.
pub fn node(group: &str) -> String {
    format!("{NODE}{group}")
}

impl LimitGroups {
    /// The most generous limits of the groups for which `may` finds the permission; those for
    /// everybody count for players without a group.
    pub fn of(&self, may: impl Fn(&str) -> bool) -> Limits {
        let is_unrestricted = may(UNRESTRICTED);
        let own = self.groups.iter().filter(|(name, _)| may(&node(name)));
        // Whoever may do everything has the permission of a stricter group as well.
        let everybody = is_unrestricted.then_some(*self.groups.base());
        let all = everybody.into_iter().chain(own.map(|(_, group)| *group));
        let limits = all.reduce(Limits::or).unwrap_or(*self.groups.base());
        if is_unrestricted {
            let mut lifted = Limits([UNLIMITED; KEYS.len()]);
            for limit in ALWAYS {
                lifted.0[limit as usize] = limits.get(limit);
            }
            return lifted;
        }
        limits
    }

    /// The value of a limit in each group, and for everybody.
    fn all(&self, limit: Limit) -> impl Iterator<Item = u64> {
        let groups = self.groups.iter().map(|(_, group)| group);
        let all = groups.chain([self.groups.base()]);
        all.map(move |limits| limits.get(limit))
    }

    /// The strictest value that a limit has in any group.
    pub fn least(&self, limit: Limit) -> u64 {
        self.all(limit).min().unwrap_or(0)
    }

    /// The most generous value that a limit has in any group.
    pub fn most(&self, limit: Limit) -> u64 {
        self.all(limit).max().unwrap_or(UNLIMITED)
    }

    /// How many groups an admin has added.
    pub fn count(&self) -> usize {
        self.groups.iter().count()
    }

    /// The names of the groups [`of`](Self::of) goes by.
    pub fn names(&self, may: impl Fn(&str) -> bool) -> Vec<&str> {
        let own = self.groups.iter().map(|(name, _)| name);
        let mut names: Vec<_> = own.filter(|name| may(&node(name))).collect();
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
