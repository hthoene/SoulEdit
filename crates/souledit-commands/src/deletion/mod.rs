//! Deleting chosen chunks and bringing them back: which ones go, in which order, and what is told.
//! What the server has to do is behind [`Ground`].

mod records;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashSet};
use std::future::Future;
use std::io;
use std::sync::Arc;

use souledit_core::common::pos::{BlockBox, ChunkPos};
use souledit_core::common::shape::Shape;
use soulkit::message::{Message, Tone};

use crate::edit::grouped;
use crate::limits::Limit;
use crate::settings::{Chunks, Settings};
use crate::{NewDeletion, NewRestoring};

pub use records::{Deletion, Records};

/// The most chunks that a command looks at: 16,384 blocks square.
pub const MOST: u64 = 1 << 20;

const DAY_MS: u64 = 86_400_000;

/// A world whose chunks are deleted. Every call may wait for files; what also waits for ticks answers
/// later where nothing may wait.
pub trait Ground {
    /// Keeps edits out of chunks while it lives.
    type Reserved;

    /// The time in milliseconds since 1970.
    fn now_ms(&self) -> u64;

    /// The megabytes that are free on the disk.
    fn free_mb(&self) -> Result<u64, Refusal>;

    /// The places around which chunks may have to stay; homes only if they are asked for.
    fn places(&self, with_homes: bool) -> impl Future<Output = Result<Vec<Place>, Refusal>>;

    /// For how many milliseconds each chunk was not saved, all of one region; `None` if it is not
    /// stored.
    fn unsaved_ms(
        &self,
        chunks: &[ChunkPos],
    ) -> impl Future<Output = Result<Vec<Option<u64>>, Refusal>>;

    /// Whether the sender may edit every block of a chunk.
    fn may_edit(&self, chunk: ChunkPos) -> bool;

    /// Keeps edits out of those of the chunks in which none runs or waits; `None` if the server
    /// stops.
    fn reserve(
        &self,
        chunks: Vec<ChunkPos>,
    ) -> impl Future<Output = Option<(Self::Reserved, Vec<ChunkPos>)>>;

    /// Makes a place in which deleted chunks are kept, and answers its name.
    fn create(&self) -> Result<String, Refusal>;

    /// Deletes chunks of one region and tells for each why it stays, if it does.
    fn remove(
        &self,
        run: &str,
        chunks: &[ChunkPos],
    ) -> impl Future<Output = Result<Vec<Option<Stays>>, Refusal>>;

    /// Takes those out of the chunks, all of one region, that the world has.
    fn leave_missing(
        &self,
        region: [i32; 2],
        chunks: &mut HashSet<ChunkPos>,
    ) -> impl Future<Output = Result<(), Refusal>>;

    /// Brings all chunks of a deletion back that are not there.
    fn restore(&self, run: &str) -> impl Future<Output = Result<Restored, Refusal>>;

    /// The bytes that a deletion takes on the disk.
    fn bytes(&self, run: &str) -> Result<u64, Refusal>;

    /// Deletes the kept chunks of a deletion for good.
    fn discard(&self, run: &str) -> Result<(), Refusal>;
}

/// Why the server does not do it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// A plugin generates the world.
    Generator,
    /// The spawn or homes are to stay, and the server does not tell where they are.
    Places,
    /// The world or the server is about to go. What was under way may have happened or not.
    Gone,
    /// Something else went wrong.
    Failed(String),
}

/// A chunk around which others may have to stay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// The spawn of the world.
    Spawn(ChunkPos),
    /// A bed, or where a player has died or left the game.
    Home(ChunkPos),
}

/// What bringing chunks back has done.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Restored {
    /// Chunks that are back.
    pub back: u64,
    /// Chunks that are there already, or near somebody. Their old ones are still kept.
    pub present: u64,
    /// Whether some cannot be read.
    pub is_damaged: bool,
}

macro_rules! reasons {
    ($($(#[doc = $about:literal])* $name:ident $text:literal,)*) => {
        /// Why a chunk stays.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Stays { $($(#[doc = $about])* $name),* }

        /// The texts that tell it.
        const REASONS: [&str; [$($text),*].len()] = [$($text),*];
    };
}

reasons! {
    /// A player is there or near.
    Player "chunk.delchunks.stays.player",
    /// Something keeps it loaded.
    Loaded "chunk.delchunks.stays.loaded",
    /// It was saved meanwhile.
    Changed "chunk.delchunks.stays.changed",
    /// An edit runs or waits there.
    Edit "chunk.delchunks.stays.edit",
    /// The sender may not edit all of it.
    Protected "chunk.delchunks.stays.protected",
    /// It is near the spawn.
    Spawn "chunk.delchunks.stays.spawn",
    /// It is near a bed or something like that.
    Home "chunk.delchunks.stays.home",
    /// It was saved more recently than asked for.
    Recent "chunk.delchunks.stays.recent",
    /// It cannot be read, so it could not be brought back.
    Unreadable "chunk.delchunks.stays.unreadable",
    /// There is nothing to delete.
    Missing "chunk.delchunks.stays.missing",
}

/// How far a deletion is.
#[derive(Debug, Default)]
struct Progress {
    run: Option<String>,
    deleted: u64,
    stays: [u64; REASONS.len()],
    /// The chunks of a call that failed.
    unclear: usize,
}

/// Why a deletion ends early.
#[derive(Debug)]
enum Stop {
    Refused(Refusal),
    Disk(u64),
    Record(io::Error),
    Cancelled,
}

impl From<Refusal> for Stop {
    fn from(refusal: Refusal) -> Self {
        Self::Refused(refusal)
    }
}

impl From<io::Error> for Stop {
    fn from(error: io::Error) -> Self {
        Self::Record(error)
    }
}

/// The number of chunks in the rectangle around a box.
pub fn spread(bounds: BlockBox) -> u64 {
    let (low, high) = (bounds.min().section(), bounds.max().section());
    let along = |low: i32, high: i32| u64::from(high.abs_diff(low)) + 1;
    along(low.x, high.x) * along(low.z, high.z)
}

/// The chunks in which the shape has blocks.
pub fn touched(shape: &Arc<dyn Shape>) -> Vec<ChunkPos> {
    let bounds = shape.bounds();
    let has_blocks = |chunk: &ChunkPos| {
        let mut heights = bounds.section_heights();
        heights.any(|y| !shape.blocks_in(chunk.section(y)).is_empty())
    };
    let chunks = shape.chunks().unwrap_or_else(|| bounds.chunks().collect());
    chunks.into_iter().filter(has_blocks).collect()
}

/// The chunks by their regions, of which the server takes one at a time.
fn by_region(chunks: impl IntoIterator<Item = ChunkPos>) -> BTreeMap<[i32; 2], Vec<ChunkPos>> {
    let mut regions = BTreeMap::<_, Vec<_>>::new();
    for chunk in chunks {
        let region = [chunk.x >> 5, chunk.z >> 5];
        regions.entry(region).or_default().push(chunk);
    }
    regions
}

/// The command that brings chunks back, to click.
fn back(number: usize) -> Message {
    Message::typed(match number {
        1 => "/restorechunks".to_owned(),
        _ => format!("/restorechunks {number}"),
    })
}

/// What somebody has to know before they confirm; `count` says how many chunks.
pub fn warning(count: Message, settings: &Chunks) -> Message {
    let back = match settings.restore_days {
        0 => Message::new("chunk.delchunks.confirm-for-good"),
        days => Message::new("chunk.delchunks.confirm-back")
            .arg(back(1))
            .arg(days),
    };
    let mut parts = vec![count, Message::text(" "), back];
    if settings.keep_homes < 0 {
        parts.push(Message::text(" "));
        parts.push(Message::new("chunk.delchunks.confirm-homes"));
    }
    Message::join(parts)
}

/// Deletes chunks, one region after another, until all are gone or `is_cancelled`. Answers what
/// to tell. Before the server deletes a chunk, the records say so: whenever it stops, no undo
/// takes a new chunk for the old one.
pub async fn delete<G: Ground>(
    order: &NewDeletion,
    ground: &G,
    records: &Records,
    settings: &Chunks,
    is_cancelled: impl Fn() -> bool,
) -> Vec<Message> {
    let mut progress = Progress::default();
    let stop = progress
        .go(order, ground, records, settings, is_cancelled)
        .await;
    let mut lines = vec![match progress.deleted {
        0 => Message::new("chunk.delchunks.nothing").tone(Tone::Error),
        count => Message::new("chunk.delchunks.done").arg(grouped(count)),
    }];
    if progress.deleted > 0 && settings.restore_days > 0 {
        let within = Message::new("chunk.delchunks.back").arg(back(1));
        lines.push(within.arg(settings.restore_days));
    }
    for (text, count) in REASONS.into_iter().zip(progress.stays) {
        if count > 0 {
            lines.push(Message::new(text).arg(grouped(count)).tone(Tone::Error));
        }
    }
    if let Err(stop) = stop {
        lines.push(match stop {
            Stop::Cancelled => Message::new("chunk.delchunks.cancelled"),
            stop => Message::new("chunk.delchunks.failed")
                .arg(stop.why())
                .tone(Tone::Error),
        });
    }
    if progress.unclear > 0 {
        let unclear = Message::new("chunk.delchunks.unclear").arg(progress.unclear);
        lines.push(unclear.tone(Tone::Error));
    }
    lines
}

impl Progress {
    async fn go<G: Ground>(
        &mut self,
        order: &NewDeletion,
        ground: &G,
        records: &Records,
        settings: &Chunks,
        is_cancelled: impl Fn() -> bool,
    ) -> Result<(), Stop> {
        let mut chunks = touched(&order.shape);
        self.leave_places(&mut chunks, ground, settings).await?;
        for chunks in by_region(chunks).into_values() {
            if is_cancelled() {
                return Err(Stop::Cancelled);
            }
            let free_mb = ground.free_mb()?;
            if free_mb < u64::from(settings.min_free_mb) {
                return Err(Stop::Disk(free_mb));
            }
            self.region(order, chunks, ground, records).await?;
        }
        Ok(())
    }

    fn stay(&mut self, why: Stays, count: usize) {
        self.stays[why as usize] += count as u64;
    }

    /// Keeps the chunks for which `goes` answers yes and counts the others.
    fn sift(
        &mut self,
        chunks: &mut Vec<ChunkPos>,
        why: Stays,
        goes: impl FnMut(&ChunkPos) -> bool,
    ) {
        let before = chunks.len();
        chunks.retain(goes);
        self.stay(why, before - chunks.len());
    }

    async fn leave_places(
        &mut self,
        chunks: &mut Vec<ChunkPos>,
        ground: &impl Ground,
        settings: &Chunks,
    ) -> Result<(), Refusal> {
        if settings.keep_spawn < 0 && settings.keep_homes < 0 {
            return Ok(());
        }
        for place in ground.places(settings.keep_homes >= 0).await? {
            let (at, reach, why) = match place {
                Place::Spawn(at) => (at, settings.keep_spawn, Stays::Spawn),
                Place::Home(at) => (at, settings.keep_homes, Stays::Home),
            };
            if let Ok(reach) = u32::try_from(reach) {
                let is_near =
                    |chunk: &ChunkPos| at.x.abs_diff(chunk.x).max(at.z.abs_diff(chunk.z)) <= reach;
                self.sift(chunks, why, |chunk| !is_near(chunk));
            }
        }
        Ok(())
    }

    /// Deletes the chunks of one region.
    async fn region<G: Ground>(
        &mut self,
        order: &NewDeletion,
        mut chunks: Vec<ChunkPos>,
        ground: &G,
        records: &Records,
    ) -> Result<(), Stop> {
        if let Some(least) = order.unsaved_ms {
            let mut ages = ground.unsaved_ms(&chunks).await?.into_iter();
            // One that is not stored is told as such in the end.
            self.sift(&mut chunks, Stays::Recent, |_| {
                ages.next().flatten().is_none_or(|age| age >= least)
            });
        }
        self.sift(&mut chunks, Stays::Protected, |&chunk| {
            ground.may_edit(chunk)
        });
        if chunks.is_empty() {
            return Ok(());
        }
        // An edit that is ordered from now on finds the new chunks.
        let now_ms = ground.now_ms();
        let count = chunks.len();
        let reserved = ground.reserve(chunks).await.ok_or(Refusal::Gone)?;
        let (_reserved, chunks) = reserved;
        self.stay(Stays::Edit, count - chunks.len());
        if chunks.is_empty() {
            return Ok(());
        }
        let run = match &self.run {
            Some(run) => run.clone(),
            None => ground.create()?,
        };
        self.run = Some(run.clone());
        records.begin(&run, &order.world, now_ms, &chunks)?;
        let removed = self.remove(&run, &chunks, ground).await;
        let stayed = removed.inspect_err(|_| self.unclear = chunks.len())?;
        self.deleted += (chunks.len() - stayed.len()) as u64;
        records.stayed(&run, &stayed)?;
        Ok(())
    }

    /// Answers which chunks have stayed.
    async fn remove(
        &mut self,
        run: &str,
        chunks: &[ChunkPos],
        ground: &impl Ground,
    ) -> Result<HashSet<ChunkPos>, Refusal> {
        let mut stayed = HashSet::new();
        let mut again = Vec::new();
        for (&chunk, why) in chunks.iter().zip(ground.remove(run, chunks).await?) {
            match why {
                None => {}
                Some(Stays::Changed) => again.push(chunk),
                Some(why) => {
                    self.stay(why, 1);
                    stayed.insert(chunk);
                }
            }
        }
        if !again.is_empty() {
            for (&chunk, why) in again.iter().zip(ground.remove(run, &again).await?) {
                if let Some(why) = why {
                    self.stay(why, 1);
                    stayed.insert(chunk);
                }
            }
        }
        Ok(stayed)
    }
}

impl Stop {
    fn why(&self) -> Message {
        match self {
            Self::Refused(refusal) => refusal.why(),
            Self::Disk(free_mb) => Message::new("chunk.delchunks.why.disk").arg(grouped(*free_mb)),
            Self::Record(error) => Message::text(error.to_string()),
            Self::Cancelled => Message::new("chunk.delchunks.cancelled"),
        }
    }
}

impl Refusal {
    fn why(&self) -> Message {
        match self {
            Self::Generator => Message::new("chunk.delchunks.why.generator"),
            Self::Places => Message::new("chunk.delchunks.why.places"),
            Self::Gone => Message::new("chunk.delchunks.why.gone"),
            Self::Failed(why) => Message::text(why.clone()),
        }
    }
}

/// Brings the chunks of a deletion back that nobody has seen since. Answers what to tell.
pub async fn restore<G: Ground>(
    order: &NewRestoring,
    ground: &G,
    records: &Records,
) -> Vec<Message> {
    let failed = |why: Message| {
        let failed = Message::new("chunk.restorechunks.failed").arg(why);
        vec![failed.tone(Tone::Error)]
    };
    match bring_back(order, ground, records).await {
        Ok(lines) => lines,
        Err(stop) => failed(stop.why()),
    }
}

async fn bring_back(
    order: &NewRestoring,
    ground: &impl Ground,
    records: &Records,
) -> Result<Vec<Message>, Stop> {
    let mut deletions = records.deletions()?;
    deletions.retain(|deletion| deletion.world == order.world);
    let Some(deletion) = deletions.get(order.number.saturating_sub(1)) else {
        let none = match deletions.len() {
            0 => Message::new("chunk.restorechunks.nothing"),
            count => Message::new("chunk.restorechunks.fewer").arg(count),
        };
        return Ok(vec![none.tone(Tone::Error)]);
    };
    let run = &deletion.run;
    // The server tells how many come back, not which: those that are not there now.
    let mut missing = HashSet::new();
    for (region, chunks) in by_region(deletion.chunks()) {
        let mut chunks = chunks.into_iter().collect();
        ground.leave_missing(region, &mut chunks).await?;
        missing.extend(chunks);
    }
    if !missing.iter().all(|&chunk| ground.may_edit(chunk)) {
        let what = Message::new("chunk.restorechunks.protected");
        return Ok(vec![what.tone(Tone::Error)]);
    }
    let restored = ground.restore(run).await?;
    // Otherwise some of them are loaded or near somebody, and nobody knows which: then an undo
    // leaves all of them out.
    if restored.back == missing.len() as u64 {
        records.returned(run, ground.now_ms(), &missing)?;
    }
    let mut lines = vec![Message::new("chunk.restorechunks.done").arg(grouped(restored.back))];
    if restored.present > 0 {
        // Deleting them makes this one more deletion ago.
        let present = Message::new("chunk.restorechunks.present").arg(grouped(restored.present));
        lines.push(present.arg(back(order.number + 1)).tone(Tone::Error));
    }
    if restored.is_damaged {
        lines.push(Message::new("chunk.restorechunks.damaged").tone(Tone::Error));
    }
    if restored.present == 0 {
        ground.discard(run)?;
        records.forget(run)?;
    }
    Ok(lines)
}

/// Deletes for good what was kept for longer than the settings say, and what takes too much disk.
/// `ground` gives a world if it is loaded; what belongs to others waits for them.
pub fn tidy<G: Ground>(
    records: &Records,
    settings: &Settings,
    now_ms: u64,
    ground: impl Fn(&str) -> Option<G>,
) -> Result<(), String> {
    let deletions = records.deletions().map_err(|error| error.to_string())?;
    if deletions.is_empty() {
        return Ok(());
    }
    let days = u64::from(settings.chunks.restore_days);
    let earliest = now_ms.saturating_sub(days * DAY_MS);
    let mut left = u64::from(settings.chunks.restore_mb) << 20;
    let mut problem = Ok(());
    for (at, deletion) in deletions.iter().enumerate() {
        let Some(ground) = ground(&deletion.world) else {
            continue;
        };
        let run = &deletion.run;
        let bytes = ground.bytes(run).unwrap_or(0);
        let fits = at == 0 || bytes <= left;
        left = left.saturating_sub(bytes);
        // One without chunks has nothing to bring back.
        if days > 0 && deletion.time_ms() >= earliest && fits && !deletion.chunks().is_empty() {
            continue;
        }
        let discarded = match ground.discard(run) {
            Ok(()) => records.forget(run).map_err(|error| error.to_string()),
            Err(refusal) => Err(format!("{refusal:?}")),
        };
        problem = problem.and(discarded);
    }
    let days = settings.limits.most(Limit::HistoryDays);
    let oldest = now_ms.saturating_sub(days.saturating_mul(DAY_MS));
    problem.and(
        records
            .forget_before(oldest)
            .map_err(|error| error.to_string()),
    )
}
