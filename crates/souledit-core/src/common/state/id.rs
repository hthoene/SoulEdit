//! Numbers of block states and sets of them.

/// A block state by the server's number for this run. Files store text instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StateId(u16);

impl StateId {
    /// In content to be written: leave the block that is there.
    pub const KEEP: Self = Self(u16::MAX);

    /// The first number that stands for a [stamp](Self::stamp).
    const FIRST_STAMP: u16 = 0xff00;

    /// What a pattern puts where a whole build is to come: the number of the stamp of the edit, up to
    /// 254. [`Operation::stamped`](crate::op::Operation::stamped) puts the build there, so none of
    /// these ever reaches the world.
    pub(crate) const fn stamp(number: u8) -> Option<Self> {
        if number < u8::MAX {
            Some(Self(Self::FIRST_STAMP | number as u16))
        } else {
            None
        }
    }

    /// The counterpart of [`stamp`](Self::stamp).
    pub(crate) const fn as_stamp(self) -> Option<u8> {
        let [high, number] = self.0.to_be_bytes();
        if high == 0xff && number < u8::MAX {
            Some(number)
        } else {
            None
        }
    }

    /// The state with the server's number, if it fits.
    #[allow(clippy::cast_possible_truncation, reason = "checked to fit")]
    pub const fn new(id: u32) -> Option<Self> {
        if id < Self::FIRST_STAMP as u32 {
            Some(Self(id as u16))
        } else {
            None
        }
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

/// A set of block states, one bit per state up to the highest one in the set. Never holds
/// [`StateId::KEEP`].
#[derive(Clone, Debug, Default)]
pub struct StateSet {
    words: Vec<u64>,
}

impl StateSet {
    /// A set without states.
    pub const fn new() -> Self {
        Self { words: Vec::new() }
    }

    /// The states with the numbers below `count`.
    pub(super) fn first(count: usize) -> Self {
        let mut words = vec![!0; count / 64];
        if !count.is_multiple_of(64) {
            words.push((1 << (count % 64)) - 1);
        }
        Self { words }
    }

    /// Whether the state is in the set.
    pub fn contains(&self, state: StateId) -> bool {
        self.words
            .get(usize::from(state.0 >> 6))
            .is_some_and(|word| word >> (state.0 & 63) & 1 == 1)
    }

    /// Adds a state.
    pub fn insert(&mut self, state: StateId) {
        if state == StateId::KEEP {
            return;
        }
        let at = usize::from(state.0 >> 6);
        if at >= self.words.len() {
            self.words.resize(at + 1, 0);
        }
        self.words[at] |= 1 << (state.0 & 63);
    }

    /// Adds the states of `other`.
    pub fn unite(&mut self, other: &Self) {
        if self.words.len() < other.words.len() {
            self.words.resize(other.words.len(), 0);
        }
        for (word, other) in self.words.iter_mut().zip(&other.words) {
            *word |= other;
        }
    }

    /// Keeps only states that are in `other` too.
    pub fn intersect(&mut self, other: &Self) {
        self.words.truncate(other.words.len());
        for (word, other) in self.words.iter_mut().zip(&other.words) {
            *word &= other;
        }
    }

    /// Takes out the states of `other`; from all states of a table this gives the complement.
    pub fn subtract(&mut self, other: &Self) {
        for (word, other) in self.words.iter_mut().zip(&other.words) {
            *word &= !other;
        }
    }

    /// Whether no state is in the set.
    pub fn is_empty(&self) -> bool {
        self.words.iter().all(|&word| word == 0)
    }

    /// The states in ascending order.
    pub fn iter(&self) -> impl Iterator<Item = StateId> + '_ {
        (0..u16::MAX)
            .take(self.words.len() * 64)
            .map(StateId)
            .filter(|&s| self.contains(s))
    }
}

impl PartialEq for StateSet {
    fn eq(&self, other: &Self) -> bool {
        let (short, long) = if self.words.len() < other.words.len() {
            (&self.words, &other.words)
        } else {
            (&other.words, &self.words)
        };
        let (same, rest) = long.split_at(short.len());
        same == short && rest.iter().all(|&word| word == 0)
    }
}

impl Eq for StateSet {}

impl FromIterator<StateId> for StateSet {
    fn from_iter<I: IntoIterator<Item = StateId>>(states: I) -> Self {
        let mut set = Self::new();
        set.extend(states);
        set
    }
}

impl Extend<StateId> for StateSet {
    fn extend<I: IntoIterator<Item = StateId>>(&mut self, states: I) {
        for state in states {
            self.insert(state);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(ids: &[u16]) -> StateSet {
        ids.iter().map(|&id| StateId(id)).collect()
    }

    #[test]
    fn sets_of_different_length_combine() {
        let (low, high) = (set(&[1, 5]), set(&[5, 900]));
        let [mut and, mut or, mut without] = [(); 3].map(|()| low.clone());
        and.intersect(&high);
        or.unite(&high);
        without.subtract(&high);
        assert_eq!(
            [and, or, without],
            [set(&[5]), set(&[1, 5, 900]), set(&[1])]
        );
        let mut emptied = high.clone();
        emptied.subtract(&high);
        assert_eq!(emptied, StateSet::new());
    }

    #[test]
    fn keep_is_no_state() {
        assert_eq!(StateId::new(65535), None);
        assert_eq!(
            (StateId::KEEP.as_stamp(), StateId::stamp(255)),
            (None, None)
        );
        let stamp = StateId::stamp(254).unwrap();
        assert_eq!(
            (stamp.as_stamp(), StateId::new(stamp.get().into())),
            (Some(254), None)
        );
        assert!(set(&[65535]).is_empty());
        assert_eq!(
            set(&[65534, 0])
                .iter()
                .map(StateId::get)
                .collect::<Vec<_>>(),
            [0, 65534]
        );
    }
}
