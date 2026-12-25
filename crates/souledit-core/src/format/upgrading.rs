//! Brings the block entities and entities of a file of an older version to the server's version.

use super::FormatError;
use super::parts::Parts;
use crate::upgrade::{Queue, Record, RecordKind};

/// As many upgraded entities as a step takes.
const ENTITIES: usize = 128;

/// A file whose data is upgraded.
#[derive(Debug)]
pub struct Upgrading {
    parts: Parts,
    queue: Queue<Record>,
    /// The next record to upgrade: a block entity or, behind them, an entity.
    next: usize,
    /// How many are upgraded.
    done: usize,
    count: usize,
    /// How many of the entities are at their place.
    taken: usize,
}

impl Upgrading {
    /// Begins with what a file has; gives it back if there is nothing to do.
    pub fn new(parts: Parts) -> Result<Self, Box<Parts>> {
        let count = parts.records();
        match parts.upgrade().filter(|_| count > 0) {
            Some((origin, upgraders)) => Ok(Self {
                parts,
                queue: Queue::new(origin, upgraders),
                next: 0,
                done: 0,
                count,
                taken: 0,
            }),
            None => Err(Box::new(parts)),
        }
    }

    /// How many records are upgraded, and how many there are. Stacks of blocks that were upgraded
    /// before count too.
    pub const fn progress(&self) -> [usize; 2] {
        let before = self.parts.named;
        [before + self.done, before + self.count]
    }

    /// Goes on with a few records; `true` once all are upgraded.
    pub fn step(&mut self) -> Result<bool, FormatError> {
        let Self {
            parts, next, taken, ..
        } = self;
        let first = parts.block_entities.len();
        let done = self.queue.step(|| {
            let number = *next;
            let record = if let Some((_, data)) = parts.block_entities.get(number) {
                Record {
                    kind: RecordKind::BlockEntity,
                    number,
                    version: parts.version_of(data),
                    data: data.clone(),
                }
            } else {
                let number = number - first;
                let data = &parts.old_entities.get(number)?.data;
                Record {
                    kind: RecordKind::Entity,
                    number,
                    version: parts.version_of(data),
                    data: data.clone(),
                }
            };
            *next += 1;
            Some(record)
        });
        self.done += done.len();
        for (kind, number, data) in done {
            match kind {
                RecordKind::BlockEntity => parts.renew(number, data)?,
                RecordKind::Entity => parts.renew_entity(number, data)?,
            }
        }
        if self.done < self.count {
            return Ok(false);
        }
        // They come in the order of the file, whoever was first here.
        let until = (*taken + ENTITIES).min(parts.old_entities.len());
        for number in *taken..until {
            parts.take_upgraded(number)?;
        }
        *taken = until;
        Ok(until == parts.old_entities.len())
    }

    /// The file with everything as it would be now.
    pub fn finish(self) -> Parts {
        self.parts
    }
}
