//! Paying for the blocks of an edit with items, after the change limit is counted.
//!
//! Items are taken before anything is written. What was paid and not written goes back once, when
//! the edit is over, together with what it has set free. So nothing is ever there twice, however
//! the edit ends; only a crash of the server can lose items.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::fmt::{self, Debug};
use std::sync::Arc;

use super::compute::{Column, Content, Job, guarded};
use super::{Failure, Piece};
use crate::common::biome::BiomeId;
use crate::common::pos::{BlockIndex, SECTION_BLOCKS};
use crate::common::section::{BlockSet, Section, SectionContent};
use crate::common::state::StateId;
use crate::prices::{Item, Price, Prices};

/// Items and how many of each.
pub type Items = Vec<(Item, u64)>;

/// Where the items for an edit come from and go to, such as the inventory of a player.
pub trait Purse: Debug + Send {
    /// Takes as many of the items as there are and answers how many were taken, now or later. There
    /// is no other question before the answer.
    fn ask(&mut self, wanted: &Items, answer: Answer);

    /// Answers an open question at once if nothing was taken yet.
    fn revoke(&mut self);

    /// The edit is over. `back` was taken for blocks that are not there, `earned` are the items of
    /// the blocks it has removed.
    fn settle(self: Box<Self>, back: Items, earned: Items);
}

/// Tells an edit what was taken. Dropped without a word, it says: nothing.
pub struct Answer(Option<Box<dyn FnOnce(Items) + Send>>);

impl Answer {
    /// Calls `tell` with the items.
    pub fn new(tell: impl FnOnce(Items) + Send + 'static) -> Self {
        Self(Some(Box::new(tell)))
    }

    /// These were taken.
    pub fn taken(mut self, items: Items) {
        if let Some(tell) = self.0.take() {
            tell(items);
        }
    }
}

impl Drop for Answer {
    fn drop(&mut self) {
        if let Some(tell) = self.0.take() {
            tell(Items::new());
        }
    }
}

impl Debug for Answer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Answer")
    }
}

/// How an edit pays.
#[derive(Debug)]
pub struct Payment {
    /// For what.
    pub terms: Terms,
    /// With what.
    pub purse: Box<dyn Purse>,
}

/// What an edit pays for.
#[derive(Clone, Debug)]
pub struct Terms {
    /// The price of each block.
    pub prices: Arc<Prices>,
    /// Which blocks it pays that it places.
    pub charge: Charge,
    /// Whether it gets the items of the blocks it removes.
    pub earns: bool,
    /// Whether what it places keeps its data, such as the contents of chests.
    pub keeps_data: bool,
}

/// Which blocks are paid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Charge {
    /// None.
    Nothing,
    /// Those that have a price. The others are free.
    Priced,
    /// All. Those without an item cannot be placed.
    Everything,
}

/// Something that was missing for blocks an edit has left out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Missing {
    /// The name of the item, or of the block if no item places it.
    pub name: Arc<str>,
    /// How many.
    pub count: u64,
    /// Whether an item places it.
    pub has_item: bool,
}

/// What a section of an edit costs and earns.
#[derive(Clone, Debug, Default)]
pub(super) struct Bill {
    pub charge: Items,
    pub earned: Items,
    /// Where nothing is earned, because it is not what the edit was to remove.
    pub others: Option<Box<BlockSet>>,
}

/// The payments of an edit while it runs.
#[derive(Debug)]
pub(super) struct Till {
    pub terms: Arc<Terms>,
    purse: Box<dyn Purse>,
    /// Counted chunks that are not paid yet.
    pub waiting: VecDeque<Column>,
    /// The chunks of the open question, and what it asks for.
    pub asked: Vec<Column>,
    pub wanted: Items,
    /// Whether there is an open question or a job at work.
    pub is_busy: bool,
    /// Items of which there are no more. Nobody asks for them again.
    pub spent: BTreeSet<Item>,
    back: BTreeMap<Item, u64>,
    earned: BTreeMap<Item, u64>,
    pub missing: BTreeMap<Item, u64>,
    refused: HashMap<StateId, u64>,
}

/// Leaves out the blocks for which the items did not suffice.
#[derive(Debug)]
pub(super) struct Share {
    pub terms: Arc<Terms>,
    pub columns: Vec<Column>,
    /// What was taken and is not used yet.
    pub left: BTreeMap<Item, u64>,
    pub missing: BTreeMap<Item, u64>,
    /// Buffers of sections in which nothing changes any more.
    pub spare: Vec<SectionContent>,
    /// How many of the chunks are done.
    done: usize,
    pub failure: Option<Failure>,
}

fn add(items: &mut Items, item: Item, count: u64) {
    match items.iter_mut().find(|(known, _)| *known == item) {
        Some((_, known)) => *known += count,
        None => items.push((item, count)),
    }
}

fn add_all(into: &mut BTreeMap<Item, u64>, items: impl IntoIterator<Item = (Item, u64)>) {
    for (item, count) in items {
        *into.entry(item).or_default() += count;
    }
}

/// Leaves blocks and their data as they are and answers how many positions still change.
fn leave(section: &mut SectionContent, blocks: &BlockSet) -> u32 {
    section.blocks.fill_set(blocks, StateId::KEEP);
    section
        .block_entities
        .retain(|entity| !blocks.contains(entity.block));
    let mut changed = section.blocks.blocks_where(|state| state != StateId::KEEP);
    for entity in &section.block_entities {
        changed.insert(entity.block);
    }
    if let Some(biomes) = &section.biomes {
        changed.unite(&biomes.blocks_where(|biome| biome != BiomeId::KEEP));
    }
    changed.count()
}

impl Terms {
    /// Leaves out what cannot be paid. Answers the blocks and how many still change, `None` if
    /// all of them do.
    pub(super) fn refuse(&self, new: &mut SectionContent) -> Option<(Vec<(StateId, u32)>, u32)> {
        if self.charge != Charge::Everything {
            return None;
        }
        let palette = new.blocks.palette().iter();
        let impossible = palette.filter(|&&state| self.prices.of(state) == Price::Impossible);
        let mut all = BlockSet::EMPTY;
        let mut refused = Vec::new();
        for &state in impossible {
            let mut blocks = new.blocks.blocks_of(state);
            blocks.subtract(&all);
            if !blocks.is_empty() {
                refused.push((state, blocks.count()));
                all.unite(&blocks);
            }
        }
        (!refused.is_empty()).then(|| (refused, leave(new, &all)))
    }

    /// Calls `with` for each position that changes: what it takes and what it sets free.
    fn each(
        &self,
        old: &Section,
        new: &Section,
        mut with: impl FnMut(BlockIndex, [Option<(Item, u8)>; 2]),
    ) {
        let mut last = [StateId::KEEP; 2];
        let mut exchange = [None; 2];
        for block in BlockIndex::all() {
            let to = new.get(block);
            if to == StateId::KEEP {
                continue;
            }
            let now = [old.get(block), to];
            if now != last {
                exchange = self.exchange(now);
                last = now;
            }
            with(block, exchange);
        }
    }

    fn exchange(&self, [old, new]: [StateId; 2]) -> [Option<(Item, u8)>; 2] {
        let [takes, gives] = self.prices.exchange(old, new);
        [
            takes.filter(|_| self.charge != Charge::Nothing),
            gives.filter(|_| self.earns),
        ]
    }

    /// What a section costs and earns, but earns nothing for `others`.
    pub(super) fn bill(
        &self,
        old: &SectionContent,
        new: &SectionContent,
        others: Option<Box<BlockSet>>,
    ) -> Bill {
        let mut bill = Bill::default();
        if let (Some(from), Some(to), None) =
            (old.blocks.as_uniform(), new.blocks.as_uniform(), &others)
        {
            if to != StateId::KEEP {
                let lists = [&mut bill.charge, &mut bill.earned];
                for (list, part) in lists.into_iter().zip(self.exchange([from, to])) {
                    let all = |(item, count)| (item, u64::from(count) * SECTION_BLOCKS as u64);
                    list.extend(part.map(all));
                }
            }
            return bill;
        }
        let is_other = |block| others.as_ref().is_some_and(|others| others.contains(block));
        self.each(&old.blocks, &new.blocks, |block, [takes, gives]| {
            if let Some((item, count)) = takes {
                add(&mut bill.charge, item, count.into());
            }
            if let Some((item, count)) = gives
                && !is_other(block)
            {
                add(&mut bill.earned, item, count.into());
            }
        });
        bill.others = others;
        bill
    }
}

impl Till {
    pub fn new(payment: Payment) -> Self {
        Self {
            terms: Arc::new(payment.terms),
            purse: payment.purse,
            waiting: VecDeque::new(),
            asked: Vec::new(),
            wanted: Items::new(),
            is_busy: false,
            spent: BTreeSet::new(),
            back: BTreeMap::new(),
            earned: BTreeMap::new(),
            missing: BTreeMap::new(),
            refused: HashMap::new(),
        }
    }

    /// Takes a chunk whose blocks are counted.
    pub fn take(&mut self, mut column: Column) {
        for (state, count) in column.dues().refused.drain(..) {
            *self.refused.entry(state).or_default() += u64::from(count);
        }
        self.waiting.push_back(column);
    }

    /// What chunks cost, and whether some of it is spent already.
    pub fn sum(&self, columns: &[Column]) -> (Items, bool) {
        let mut wanted = Items::new();
        let mut lacks = false;
        for &(item, count) in columns
            .iter()
            .flat_map(Column::bills)
            .flat_map(|b| &b.charge)
        {
            if self.spent.contains(&item) {
                lacks = true;
            } else {
                add(&mut wanted, item, count);
            }
        }
        (wanted, lacks)
    }

    pub fn ask(&mut self, wanted: Items, columns: Vec<Column>, answer: Answer) {
        self.asked = columns;
        self.wanted = wanted;
        self.purse.ask(&self.wanted, answer);
    }

    pub fn revoke(&mut self) {
        self.purse.revoke();
    }

    /// Items that were taken for nothing.
    pub fn give_back(&mut self, items: impl IntoIterator<Item = (Item, u64)>) {
        add_all(&mut self.back, items);
    }

    /// What a chunk has paid that is not written and never will be.
    pub fn drop_paid(&mut self, column: &Column) {
        for bill in column.bills().iter().skip(column.written) {
            add_all(&mut self.back, bill.charge.iter().copied());
        }
    }

    /// These sections are written.
    pub fn written(&mut self, bills: &[Bill]) {
        for bill in bills {
            add_all(&mut self.earned, bill.earned.iter().copied());
        }
    }

    /// Something else has changed blocks of a chunk after they were read: `truths` is what is there
    /// now. What costs less by that is paid back, and what costs more is left as it is.
    pub fn correct(&mut self, column: &mut Column, truths: &[SectionContent]) {
        for truth in truths {
            let place = column.sections.iter().position(|new| new.y == truth.y);
            let Some(place) = place.filter(|&place| place < column.bills().len()) else {
                continue;
            };
            let others = column.dues().bills[place].others.take();
            let mut others = others.unwrap_or_else(|| Box::new(BlockSet::EMPTY));
            let mut dearer = BlockSet::EMPTY;
            if let Some(known) = column.old_section(truth.y) {
                let new = &column.sections[place].blocks;
                for block in BlockIndex::all() {
                    let [was, is, to] = [&known.blocks, &truth.blocks, new].map(|s| s.get(block));
                    if was == is || to == StateId::KEEP {
                        continue;
                    }
                    others.insert(block);
                    let [paid, due] = [was, is].map(|old| self.terms.exchange([old, to])[0]);
                    let [paid, due] = [paid, due].map(|part| part.map_or(0, |(_, count)| count));
                    // Of the same item nothing was taken away, so it is not there for nothing.
                    let prices = &self.terms.prices;
                    let is_kept = self.terms.charge != Charge::Everything
                        && prices.share_item(was, to)
                        && !prices.is_same(was, is);
                    if due > paid || is_kept {
                        dearer.insert(block);
                    }
                }
            }
            if !dearer.is_empty() {
                let section = &column.sections[place];
                let mut given_up = SectionContent::keep(truth.y);
                for block in dearer.iter() {
                    given_up.blocks.set(block, section.blocks.get(block));
                }
                let entities = section.block_entities.iter();
                let entities = entities.filter(|entity| dearer.contains(entity.block));
                given_up.block_entities.extend(entities.cloned());
                column.dues().given_up.push(given_up);
                column.changed[place] = leave(&mut column.sections[place], &dearer);
            }
            let bill = self
                .terms
                .bill(truth, &column.sections[place], Some(others));
            for (item, paid) in std::mem::take(&mut column.dues().bills[place].charge) {
                let due = bill.charge.iter().find(|(other, _)| *other == item);
                let too_much = paid.saturating_sub(due.map_or(0, |&(_, due)| due));
                add_all(&mut self.back, (too_much > 0).then_some((item, too_much)));
            }
            column.dues().bills[place] = bill;
        }
    }

    /// The edit is over: gives everything back that is due, and answers what was missing. `name`
    /// names a block.
    pub fn close(self) -> Unpaid {
        let Self {
            terms,
            purse,
            back,
            earned,
            missing,
            refused,
            ..
        } = self;
        if !back.is_empty() || !earned.is_empty() {
            purse.settle(back.into_iter().collect(), earned.into_iter().collect());
        }
        let items = missing.into_iter().map(|(item, count)| Missing {
            name: Arc::clone(terms.prices.name(item)),
            count,
            has_item: true,
        });
        let blocks = refused.into_iter().map(|(state, count)| Missing {
            name: terms.prices.block(state),
            count,
            has_item: false,
        });
        let mut all: Unpaid = Vec::new();
        for one in items.chain(blocks) {
            merge(&mut all, one);
        }
        all.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));
        all
    }
}

/// What was missing for an edit, the most first.
pub type Unpaid = Vec<Missing>;

/// Adds to a list of what was missing.
pub fn merge(all: &mut Unpaid, one: Missing) {
    let is_same = |known: &&mut Missing| known.name == one.name && known.has_item == one.has_item;
    match all.iter_mut().find(is_same) {
        Some(known) => known.count += one.count,
        None => all.push(one),
    }
}

impl Share {
    /// Everything that was taken and is not written: the edit has ended meanwhile.
    pub fn all_taken(self) -> impl Iterator<Item = (Item, u64)> {
        let paid = self.done - usize::from(self.failure.is_some());
        let columns = self.columns.into_iter().take(paid);
        let bills = columns
            .filter_map(|column| column.dues)
            .flat_map(|d| d.bills);
        self.left
            .into_iter()
            .chain(bills.flat_map(|bill| bill.charge))
    }

    pub fn new(terms: Arc<Terms>, columns: Vec<Column>, taken: Items) -> Self {
        let mut left = BTreeMap::new();
        add_all(&mut left, taken);
        Self {
            terms,
            columns,
            left,
            missing: BTreeMap::new(),
            spare: Vec::new(),
            done: 0,
            failure: None,
        }
    }

    fn share(&mut self) -> bool {
        let Some(column) = self.columns.get_mut(self.done) else {
            return false;
        };
        self.done += 1;
        let mut place = 0;
        while place < column.bills().len() {
            let has = |&(item, count): &(Item, u64)| {
                self.left.get(&item).is_some_and(|&left| left >= count)
            };
            let bill = &column.bills()[place];
            if bill.charge.iter().all(has) {
                for (item, count) in &bill.charge {
                    if let Some(left) = self.left.get_mut(item) {
                        *left -= count;
                    }
                }
                place += 1;
                continue;
            }
            let y = column.sections[place].y;
            let mut unpaid = BlockSet::EMPTY;
            let (left, missing) = (&mut self.left, &mut self.missing);
            let (old, new) = (column.old_section(y), &column.sections[place].blocks);
            // The engine keeps the old content of every chunk that is paid.
            let keep = SectionContent::keep(y);
            let old = &old.unwrap_or(&keep).blocks;
            self.terms.each(old, new, |block, [takes, _]| {
                let Some((item, count)) = takes else {
                    return;
                };
                let count = u64::from(count);
                if let Some(left) = left.get_mut(&item).filter(|left| **left >= count) {
                    *left -= count;
                } else {
                    unpaid.insert(block);
                    *missing.entry(item).or_default() += count;
                }
            });
            let mut section =
                std::mem::replace(&mut column.sections[place], SectionContent::keep(y));
            let changed = leave(&mut section, &unpaid);
            if changed == 0 {
                self.spare.push(section);
                column.sections.remove(place);
                column.changed.remove(place);
                column.dues().bills.remove(place);
                continue;
            }
            let others = column.dues().bills[place].others.take();
            let bill = column
                .old_section(y)
                .map(|old| self.terms.bill(old, &section, others));
            column.dues().bills[place] = bill.unwrap_or_default();
            column.sections[place] = section;
            column.changed[place] = changed;
            place += 1;
        }
        self.done < self.columns.len()
    }
}

impl Job for Share {
    fn go_on(&mut self, _: Piece, _: u64) -> bool {
        match guarded(|| self.share()) {
            Ok(has_more) => has_more,
            Err(failure) => {
                self.failure = Some(failure);
                false
            }
        }
    }

    fn done(self) -> Content {
        Content::Shared(Box::new(self))
    }
}
