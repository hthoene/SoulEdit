//! Which blocks the edits of one brush or tool have changed already.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, PoisonError};

use super::pos::SectionPos;
use super::section::BlockSet;

/// The most sections that are remembered, 1 KiB each. After that the oldest are forgotten, so that
/// their blocks can change again.
const MOST: usize = 4096;

/// Blocks by the number of the pattern in the text and their section.
#[derive(Debug, Default)]
pub struct Marks(Mutex<Marked>);

#[derive(Debug, Default)]
struct Marked {
    /// The id of the world they lie in.
    world: String,
    edits: u64,
    sections: HashMap<(u32, SectionPos), Section>,
    /// The keys, the oldest first.
    order: VecDeque<(u32, SectionPos)>,
}

#[derive(Debug)]
struct Section {
    /// The last edit that marked blocks here.
    edit: u64,
    /// What edits before it have marked.
    before: Box<BlockSet>,
    now: Box<BlockSet>,
}

/// The marks of one pattern as one edit sees them: those of the edits before.
#[derive(Clone, Debug)]
pub struct Layer {
    marks: Arc<Marks>,
    number: u32,
    /// `None` for one that only looks.
    edit: Option<u64>,
}

impl Marks {
    /// Tells the world of the next edit. The marks of another one are gone then.
    pub fn enter(&self, world: &str) {
        let mut marked = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if marked.world != world {
            world.clone_into(&mut marked.world);
            marked.sections.clear();
            marked.order.clear();
        }
    }

    /// Whether they lie in this world.
    pub fn are_in(&self, world: &str) -> bool {
        let marked = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        marked.world == world
    }

    /// The marks of the pattern with this number for an edit that is only rehearsed: it sees what
    /// the next one would see, and leaves none.
    pub(super) fn look(marks: &Arc<Self>, number: u32) -> Layer {
        Layer {
            marks: Arc::clone(marks),
            number,
            edit: None,
        }
    }

    /// The marks of the pattern with this number for a new edit.
    pub(super) fn layer(marks: &Arc<Self>, number: u32) -> Layer {
        let mut marked = marks.0.lock().unwrap_or_else(PoisonError::into_inner);
        marked.edits += 1;
        Layer {
            marks: Arc::clone(marks),
            number,
            edit: Some(marked.edits),
        }
    }
}

impl Layer {
    /// Marks blocks and answers those of them that no edit before has marked. However often this
    /// one asks, and in whatever order, it gets the same answer.
    pub fn mark(&self, at: SectionPos, set: &BlockSet) -> BlockSet {
        let mut marked = self.marks.0.lock().unwrap_or_else(PoisonError::into_inner);
        let marked = &mut *marked;
        let key = (self.number, at);
        let Some(edit) = self.edit else {
            let mut new = set.clone();
            if let Some(section) = marked.sections.get(&key) {
                new.subtract(&section.before);
                new.subtract(&section.now);
            }
            return new;
        };
        if !marked.sections.contains_key(&key) {
            if marked.sections.len() >= MOST
                && let Some(oldest) = marked.order.pop_front()
            {
                marked.sections.remove(&oldest);
            }
            marked.order.push_back(key);
        }
        let section = marked.sections.entry(key).or_insert_with(|| Section {
            edit,
            before: Box::new(BlockSet::EMPTY),
            now: Box::new(BlockSet::EMPTY),
        });
        if section.edit < edit {
            section.edit = edit;
            section.before.unite(&section.now);
            *section.now = BlockSet::EMPTY;
        }
        let mut new = set.clone();
        new.subtract(&section.before);
        section.now.unite(&new);
        new
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_count_from_the_next_edit_on_and_have_a_bound() {
        let marks = Arc::new(Marks::default());
        marks.enter("here");
        let at = SectionPos::new(0, 0, 0);
        let row = |bits: u64| BlockSet::from_words(std::array::from_fn(|_| bits));
        let first = Marks::layer(&marks, 0);
        assert_eq!(first.mark(at, &row(3)).count(), 128);
        assert_eq!(first.mark(at, &row(6)).count(), 128, "the same edit");
        let second = Marks::layer(&marks, 0);
        assert_eq!(second.mark(at, &row(15)).count(), 64);
        for _ in 0..2 {
            let looks = Marks::look(&marks, 0);
            assert_eq!(looks.mark(at, &row(31)).count(), 64, "it leaves no marks");
        }
        assert_eq!(Marks::layer(&marks, 1).mark(at, &row(15)).count(), 256);
        assert!(Marks::layer(&marks, 0).mark(at, &row(15)).is_empty());
        for x in 1..=i32::try_from(MOST).unwrap() {
            second.mark(SectionPos::new(x, 0, 0), &row(1));
        }
        assert_eq!(marks.0.lock().unwrap().sections.len(), MOST);
        assert_eq!(Marks::layer(&marks, 0).mark(at, &row(1)).count(), 64);
        marks.enter("there");
        assert!(marks.0.lock().unwrap().sections.is_empty());
    }
}
