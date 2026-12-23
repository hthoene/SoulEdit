//! Biomes: the server's numbers for this run and their names.

/// A biome by the server's number for this run. Files store names instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BiomeId(u16);

impl BiomeId {
    /// In content to be written: leave the biome that is there.
    pub const KEEP: Self = Self(u16::MAX);

    /// The biome with the server's number, if it fits.
    pub fn new(id: u32) -> Option<Self> {
        u16::try_from(id)
            .ok()
            .map(Self)
            .filter(|&b| b != Self::KEEP)
    }

    /// The counterpart of [`get`](Self::get), also for [`KEEP`](Self::KEEP).
    #[allow(
        clippy::unnecessary_wraps,
        reason = "in the form that readers of files expect"
    )]
    pub(crate) const fn known(number: u16) -> Option<Self> {
        Some(Self(number))
    }

    /// The server's number.
    pub const fn get(self) -> u16 {
        self.0
    }
}

/// The names of all biomes, in the order of the server's numbers.
#[derive(Clone, Debug, Default)]
pub struct BiomeTable {
    names: Vec<Box<str>>,
}

impl BiomeTable {
    /// The table for names with namespace, listed by number.
    pub fn new<S: Into<Box<str>>>(names: impl IntoIterator<Item = S>) -> Self {
        Self {
            names: names.into_iter().map(Into::into).collect(),
        }
    }

    /// All names, listed by number.
    pub fn names(&self) -> &[Box<str>] {
        &self.names
    }

    /// The name of a biome, `None` for [`BiomeId::KEEP`] and unknown numbers.
    pub fn name(&self, biome: BiomeId) -> Option<&str> {
        self.names.get(usize::from(biome.0)).map(AsRef::as_ref)
    }

    /// The biome of a name; without a namespace it is one of `minecraft:`.
    pub fn find(&self, name: &str) -> Option<BiomeId> {
        let at = self.names.iter().position(|known| {
            **known == *name
                || known
                    .strip_prefix("minecraft:")
                    .is_some_and(|short| short == name)
        })?;
        BiomeId::new(u32::try_from(at).ok()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn biomes_are_found_with_and_without_the_games_namespace() {
        let table = BiomeTable::new(["minecraft:plains", "mod:plains", "mod:marsh"]);
        let name = |n| table.find(n).and_then(|b| table.name(b));
        assert_eq!(name("plains"), Some("minecraft:plains"));
        assert_eq!(name("mod:plains"), Some("mod:plains"));
        assert_eq!(name("marsh"), None);
        assert_eq!(table.name(BiomeId::KEEP), None);
    }
}
