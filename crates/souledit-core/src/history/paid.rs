//! What a history file says about the payment of its edit, and where the edit stands: the sections
//! in which it is taken back. Only so an undo gives back what was paid, once.

use std::collections::HashMap;
use std::sync::Arc;

use super::file::Journal;
use super::frame::{Head, Kind};
use super::{Direction, HistoryError, Tables};
use crate::common::bytes::{Bytes, put_block};
use crate::common::pos::{ChunkPos, SectionPos};
use crate::common::storage::StoredFile;
use crate::engine::{Charge, RecordError, Terms};
use crate::prices::Prices;

/// The version of [`Paid`] in a file.
const VERSION: u8 = 1;
const UNDONE: u8 = 1;
/// The record is about all sections.
const ALL: u8 = 2;

/// How an edit was paid, kept in its history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paid {
    /// Who has paid, and gets it back when the edit is taken back.
    pub payer: u128,
    /// Whether its blocks were paid.
    pub charges: bool,
    /// What became of the blocks it has removed.
    pub gains: Gains,
    /// The names of the blocks that cost nothing, sorted.
    pub free: Vec<String>,
}

/// What became of the blocks that an edit has removed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Gains {
    /// They are gone.
    Nothing,
    /// The player got their items, as far as they have a price.
    Given,
    /// They dropped, with what was in them.
    Dropped,
}

/// How somebody pays who asks for an undo or a redo.
#[derive(Clone, Debug)]
pub struct Payer {
    /// Who it is.
    pub player: u128,
    /// What blocks cost now.
    pub prices: Arc<Prices>,
    /// Whether they get the items of blocks they remove.
    pub earns: bool,
}

/// What an undo or redo pays for.
#[derive(Clone, Debug)]
pub struct Settlement {
    /// What it pays for.
    pub terms: Terms,
    /// Who gets the items of the blocks it removes.
    pub earner: u128,
}

/// The sections in which an edit is taken back, as far as the file says so.
#[derive(Clone, Debug, Default)]
pub(super) struct Moves {
    /// What counts for sections that are not listed.
    is_undone: bool,
    sections: HashMap<SectionPos, bool>,
}

impl Paid {
    pub(super) fn write(&self, raw: &mut Vec<u8>) {
        raw.push(VERSION);
        raw.extend_from_slice(&self.payer.to_le_bytes());
        raw.extend_from_slice(&[u8::from(self.charges), self.gains as u8]);
        for name in &self.free {
            put_block(raw, name.as_bytes());
        }
    }

    pub(super) fn read(raw: &[u8]) -> Option<Self> {
        let mut bytes = Bytes(raw);
        if bytes.u8()? != VERSION {
            return None;
        }
        let mut paid = Self {
            payer: bytes.u128()?,
            charges: bytes.u8()? != 0,
            gains: match bytes.u8()? {
                0 => Gains::Nothing,
                1 => Gains::Given,
                2 => Gains::Dropped,
                _ => return None,
            },
            free: Vec::new(),
        };
        while !bytes.is_empty() {
            paid.free.push(bytes.text()?.to_owned());
        }
        Some(paid)
    }
}

impl Moves {
    pub fn read(&mut self, chunk: ChunkPos, raw: &[u8]) -> Option<()> {
        let mut bytes = Bytes(raw);
        let flags = bytes.u8()?;
        let is_undone = flags & UNDONE != 0;
        if flags & ALL != 0 {
            self.is_undone = is_undone;
            self.sections.clear();
        }
        while !bytes.is_empty() {
            self.sections.insert(chunk.section(bytes.i32()?), is_undone);
        }
        Some(())
    }

    pub fn is_undone(&self, at: SectionPos) -> bool {
        self.sections.get(&at).copied().unwrap_or(self.is_undone)
    }

    /// Whether the edit is taken back in some sections and in others not.
    pub fn is_split(&self) -> bool {
        self.sections.values().any(|&other| other != self.is_undone)
    }
}

impl<F: StoredFile> Journal<F> {
    /// Notes that the edit is, or is no longer, taken back in these sections of a chunk; without a
    /// chunk everywhere.
    pub fn add_moves(
        &mut self,
        chunk: Option<ChunkPos>,
        heights: impl IntoIterator<Item = i32>,
        is_undone: bool,
        tables: &Tables,
    ) -> Result<(), RecordError> {
        let all = if chunk.is_none() { ALL } else { 0 };
        self.raw.push(all | if is_undone { UNDONE } else { 0 });
        for y in heights {
            self.raw.extend_from_slice(&y.to_le_bytes());
        }
        let head = Head {
            chunk: chunk.unwrap_or(ChunkPos::new(0, 0)),
            ..Head::new(Kind::Moves)
        };
        self.add(head, tables)?;
        Ok(())
    }

    pub fn add_paid(&mut self, paid: &Paid, tables: &Tables) -> std::io::Result<()> {
        paid.write(&mut self.raw);
        self.add(Head::new(Kind::Payment), tables)
    }
}

/// What an undo pays: what the edit has earned. It earns what the edit has paid.
pub(super) fn undo(
    paid: &Paid,
    now: Option<&Payer>,
    priced: impl FnOnce(&[String]) -> Arc<Prices>,
) -> Option<Settlement> {
    let gains = now.map_or(Gains::Nothing, |_| paid.gains);
    let charge = match gains {
        Gains::Nothing => Charge::Nothing,
        Gains::Given => Charge::Priced,
        Gains::Dropped => Charge::Everything,
    };
    (paid.charges || charge != Charge::Nothing).then(|| Settlement {
        terms: Terms {
            prices: priced(&paid.free),
            charge,
            earns: paid.charges,
            // The contents have dropped as well.
            keeps_data: gains != Gains::Dropped,
        },
        earner: paid.payer,
    })
}

/// What a redo pays, as an edit of its own, and what the history says of it from then on. If the
/// edit was not taken back everywhere, both payments have to do for all of it.
pub(super) fn redo(
    before: Option<&Paid>,
    now: Option<Payer>,
    is_mixed: bool,
) -> (Option<Settlement>, Option<Paid>) {
    let mut paid = now.as_ref().map(|now| Paid {
        payer: now.player,
        charges: true,
        gains: if now.earns {
            Gains::Given
        } else {
            Gains::Nothing
        },
        free: now.prices.free().to_vec(),
    });
    if let Some(before) = before {
        let paid = paid.get_or_insert_with(|| Paid {
            charges: false,
            gains: Gains::Nothing,
            ..before.clone()
        });
        if is_mixed {
            paid.gains = paid.gains.max(before.gains);
        }
    }
    if let Some(paid) = &mut paid
        && is_mixed
    {
        paid.charges &= before.is_some_and(|before| before.charges && before.free == paid.free);
    }
    let settlement = now.map(|now| Settlement {
        terms: Terms {
            prices: now.prices,
            charge: Charge::Everything,
            earns: now.earns,
            // An edit that was paid has none, but the world may have had since.
            keeps_data: before.is_some_and(|before| before.charges),
        },
        earner: now.player,
    });
    (settlement, paid)
}

/// The direction and whether an edit is taken back there after it.
pub(super) const fn leaves_undone(direction: Direction) -> bool {
    matches!(direction, Direction::Undo)
}

impl From<RecordError> for HistoryError {
    fn from(error: RecordError) -> Self {
        Self::Io(std::io::Error::other(error.to_string()))
    }
}
