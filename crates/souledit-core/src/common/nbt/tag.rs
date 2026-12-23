//! The tree in memory.

/// A value.
#[derive(Clone, Debug, PartialEq)]
#[allow(missing_docs, reason = "the names are those of the format")]
pub enum Tag {
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    ByteArray(Vec<i8>),
    String(String),
    /// Values of any kinds; files hold mixed lists in a wrapped form.
    List(Vec<Tag>),
    Compound(Compound),
    IntArray(Vec<i32>),
    LongArray(Vec<i64>),
}

/// Values by name. Sorted by name, so equal compounds have equal binary forms.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Compound {
    entries: Vec<(Box<str>, Tag)>,
}

impl Compound {
    /// A compound without entries.
    pub const fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    /// The value of a name.
    pub fn get(&self, name: &str) -> Option<&Tag> {
        self.place(name).ok().map(|at| &self.entries[at].1)
    }

    /// The value of a name, to change it.
    pub fn get_mut(&mut self, name: &str) -> Option<&mut Tag> {
        self.place(name).ok().map(|at| &mut self.entries[at].1)
    }

    /// Sets a value and answers the one that was there.
    pub fn insert(&mut self, name: impl Into<Box<str>>, value: Tag) -> Option<Tag> {
        let name = name.into();
        match self.place(&name) {
            Ok(at) => Some(std::mem::replace(&mut self.entries[at].1, value)),
            Err(at) => {
                self.entries.insert(at, (name, value));
                None
            }
        }
    }

    /// Takes a value out.
    pub fn remove(&mut self, name: &str) -> Option<Tag> {
        self.place(name).ok().map(|at| self.entries.remove(at).1)
    }

    /// The entries, sorted by name.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = (&str, &Tag)> {
        self.entries.iter().map(|(name, value)| (&**name, value))
    }

    /// Whether there are no entries.
    pub const fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// A compound of entries in any order. Of entries with the same name the last one counts.
    pub(super) fn from_entries(mut entries: Vec<(Box<str>, Tag)>) -> Self {
        if !entries.is_sorted_by(|a, b| a.0 < b.0) {
            entries.reverse();
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            entries.dedup_by(|later, kept| later.0 == kept.0);
        }
        Self { entries }
    }

    fn place(&self, name: &str) -> Result<usize, usize> {
        self.entries
            .binary_search_by(|(known, _)| (**known).cmp(name))
    }
}

impl FromIterator<(Box<str>, Tag)> for Compound {
    fn from_iter<I: IntoIterator<Item = (Box<str>, Tag)>>(entries: I) -> Self {
        Self::from_entries(entries.into_iter().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compounds_are_equal_whatever_the_order_of_entries() {
        let entry = |name: &str, n| (Box::from(name), Tag::Int(n));
        let one: Compound = [entry("b", 1), entry("a", 5), entry("b", 2)]
            .into_iter()
            .collect();
        let mut two = Compound::new();
        two.insert("a", Tag::Int(5));
        two.insert("b", Tag::Int(2));
        assert_eq!(one, two);
        assert_eq!(two.remove("a"), Some(Tag::Int(5)));
        assert_eq!(two.iter().count(), 1);
    }
}
