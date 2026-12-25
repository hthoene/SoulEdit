//! How an edit pays: each chunk after it is counted, up to eight at once, in this order.

use super::super::compute::{Column, Content, Report};
use super::super::paying::{Answer, Items, Lack, Missing, Share, merge, sort};
use super::super::{End, Executor};
use super::{Running, Tools};
use crate::common::section::SectionContent;

/// Chunks whose items are asked for together.
const MOST_ASKED: usize = 8;

impl Running {
    /// Closes the till. Answers the blocks that were left out because they were not paid or are
    /// forbidden.
    pub(super) fn unpaid(&mut self) -> Vec<Missing> {
        let unpaid = self.till.take().map(|till| till.close());
        let mut unpaid = unpaid.unwrap_or_default();
        if let Some(forbidden) = &self.forbidden {
            for (state, count) in self.refused.drain() {
                let (name, why) = (forbidden.name(state), Lack::Forbidden);
                merge(&mut unpaid, Missing { name, count, why });
            }
            sort(&mut unpaid);
        }
        unpaid
    }

    /// Has a counted chunk paid. It goes on once the items are there.
    pub(super) fn pay<E: Executor>(&mut self, tools: &mut Tools<E>, column: Column) {
        if let Some(till) = &mut self.till {
            till.take(column);
        }
        self.ask(tools);
    }

    fn ask<E: Executor>(&mut self, tools: &mut Tools<E>) {
        while let Some(till) = self.till.as_deref_mut()
            && !till.is_busy
            && !till.waiting.is_empty()
        {
            let count = till.waiting.len().min(MOST_ASKED);
            let columns: Vec<_> = till.waiting.drain(..count).collect();
            let (wanted, lacks) = till.sum(&columns);
            if !wanted.is_empty() {
                till.is_busy = true;
                self.jobs += 1;
                let (reports, edit) = (tools.reports.clone(), self.id);
                let answer = Answer::new(move |items| {
                    // Fails only when the engine is gone, and then nobody needs it.
                    let content = Content::Paid(items);
                    let _ = reports.send(Report { edit, content });
                });
                till.ask(wanted, columns, answer);
            } else if lacks {
                till.is_busy = true;
                self.share(tools, columns, Items::new());
            } else {
                for column in columns {
                    self.pass_on(column);
                }
            }
        }
    }

    /// Leaves out what the items do not suffice for.
    fn share<E: Executor>(&mut self, tools: &Tools<E>, columns: Vec<Column>, taken: Items) {
        let Some(till) = &self.till else {
            return;
        };
        self.queued_units -= columns.iter().map(Column::units_left).sum::<u64>();
        self.jobs += 1;
        let share = Share::new(std::sync::Arc::clone(&till.terms), columns, taken);
        tools.run_pieces(self.id, self.urgency, share);
    }

    /// The items for the chunks in question were taken, or some of them.
    pub fn paid<E: Executor>(&mut self, tools: &mut Tools<E>, items: Items) {
        self.jobs -= 1;
        let Some(till) = &mut self.till else {
            return;
        };
        till.is_busy = false;
        let columns = std::mem::take(&mut till.asked);
        if self.end.is_some() {
            till.give_back(items);
            for column in columns {
                tools.give_column(column);
            }
            return;
        }
        let taken = |item| items.iter().find(|(other, _)| *other == item);
        let wanted = std::mem::take(&mut till.wanted);
        let short = wanted
            .iter()
            .filter(|&&(item, count)| taken(item).is_none_or(|&(_, taken)| taken < count));
        till.spent.extend(short.map(|&(item, _)| item));
        if till.sum(&columns).1 {
            till.is_busy = true;
            self.share(tools, columns, items);
            return;
        }
        for column in columns {
            self.pass_on(column);
        }
        self.ask(tools);
        self.record(tools);
    }

    /// Takes the chunks back that were not paid as a whole.
    pub fn shared<E: Executor>(&mut self, tools: &mut Tools<E>, mut share: Share) {
        self.jobs -= 1;
        let Some(till) = &mut self.till else {
            return;
        };
        till.is_busy = false;
        tools.give_all(share.spare.drain(..));
        if self.end.is_some() || share.failure.is_some() {
            let failure = share.failure.clone();
            till.give_back(share.all_taken());
            if let Some(failure) = failure {
                self.end_early(tools, End::Failed(failure));
            }
            return;
        }
        for (item, count) in share.missing {
            *till.missing.entry(item).or_default() += count;
        }
        till.give_back(share.left.into_iter().filter(|&(_, count)| count > 0));
        for column in share.columns {
            self.queued_units += column.units_left();
            self.pass_on(column);
        }
        self.ask(tools);
        self.record(tools);
    }

    /// Before a chunk is written: `truths` differ from what was read.
    pub(super) fn correct_bills(&mut self, column: &mut Column, truths: &[SectionContent]) {
        let Some(till) = &mut self.till else {
            return;
        };
        let before = column.units_left();
        till.correct(column, truths);
        self.queued_units -= before - column.units_left();
    }
}
