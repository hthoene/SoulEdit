//! What commands that change the world have in common: the region they work in, their limits, and
//! what is told about an edit.

use std::sync::Arc;

use souledit_core::common::pos::{BlockBox, BlockPos, ChunkPos, SectionPos};
use souledit_core::common::section::BlockSet;
use souledit_core::common::shape::Shape;
use souledit_core::engine::{
    End, Failure as Broken, Lack, Missing, Progress, RecordError, Summary, Updates, Urgency,
};
use souledit_core::history::KeepLimits;
use souledit_core::op::Operation;
use souledit_core::world::WorldError;
use soulkit::command::Fault;
use soulkit::files::Problem;
use soulkit::message::{Message, Tone};

use crate::full_copy::LONGEST;
use crate::global_mask::KeptOut;
use crate::limits::{Limit, Limits, UNLIMITED};
use crate::session::Sender;
use crate::settings::{FastMode, Settings};
use crate::{Answer, Call, Failure, Host, NewEdit, Outcome, Recording};

/// The permission to change what a protection plugin does not allow.
const BYPASS: &str = "souledit.bypass.regions";

/// The permission to switch that with `//wea`.
pub const BYPASS_SWITCH: &str = "souledit.bypass.regions.switch";

/// The world ends this far from its middle along x and z.
pub const WORLD_EDGE: i32 = 30_000_000;

const DAY_MS: u64 = 24 * 60 * 60 * 1000;
const MB: u64 = 1 << 20;

/// A larger edit is no interactive one, whoever orders it.
const MOST_INTERACTIVE: u64 = 32_768;

/// Unless it lists its chunks and touches at most so many sections, such as a long line: that is
/// quickly read too.
const MOST_SECTIONS: usize = 96;

/// So many kinds of missing items are listed.
const MOST_LISTED: usize = 10;

/// Where a command works.
#[derive(Clone, Debug)]
pub struct Region {
    /// The id of the world.
    pub world: String,
    /// The part of the selection between the bottom and the top of the world.
    pub shape: Arc<dyn Shape>,
    /// Whether another part lies above or below.
    pub outside: bool,
}

/// The part of a shape in a box.
#[derive(Debug)]
pub struct Cut {
    /// The whole shape.
    pub shape: Arc<dyn Shape>,
    /// The part of its own box that counts.
    pub bounds: BlockBox,
}

impl Shape for Cut {
    fn bounds(&self) -> BlockBox {
        self.bounds
    }

    fn chunks(&self) -> Option<Vec<ChunkPos>> {
        self.shape.chunks()
    }

    fn blocks_in(&self, section: SectionPos) -> BlockSet {
        let mut blocks = self.shape.blocks_in(section);
        blocks.intersect(&BlockSet::from_box(section, &self.bounds));
        blocks
    }
}

impl Call<'_> {
    /// The selection as the region of an edit.
    pub fn region(&self) -> Result<Region, Failure> {
        self.region_from(|selected| selected)
    }

    /// What `change` makes of the selection as the region of an edit.
    pub fn region_from(
        &self,
        change: impl FnOnce(Arc<dyn Shape>) -> Arc<dyn Shape>,
    ) -> Result<Region, Failure> {
        let world = self.world()?;
        let shape = self
            .session
            .with(|session| session.selections.shape(&world))?;
        self.region_of(world, change(shape))
    }

    /// A shape as the region of an edit, if it may be that large and lies inside the world.
    pub fn region_of(&self, world: String, shape: Arc<dyn Shape>) -> Result<Region, Failure> {
        let region = self.inside(world, shape)?;
        self.check_volume(region.shape.bounds().volume())?;
        Ok(region)
    }

    /// Fails if an edit may not cover so many blocks.
    pub fn check_volume(&self, volume: u64) -> Result<(), Failure> {
        Ok(check_volume(volume, self.limits().get(Limit::Volume))?)
    }

    /// Fails if a command may not have so large a radius.
    pub fn check_radius(&self, radius: f64) -> Result<(), Failure> {
        let most = self.limits().get(Limit::Radius);
        #[allow(clippy::cast_precision_loss, reason = "no radius is as large as 2^52")]
        if radius > most as f64 {
            let what = Message::new("common.edit.radius-too-large");
            return Err(what.arg(radius.to_string()).arg(most).into());
        }
        Ok(())
    }

    /// The part of a shape that lies inside the world, whatever its size.
    pub fn inside(&self, world: String, shape: Arc<dyn Shape>) -> Result<Region, Failure> {
        Ok(inside(self.host, world, shape)?)
    }

    /// Fails if too many edits of a sender wait already.
    pub fn may_wait(&self, whose: Sender) -> Result<(), Message> {
        let most = self.limits().get(Limit::Waiting);
        let waiting = self.host.waiting(whose);
        if u64::try_from(waiting).unwrap_or(UNLIMITED) >= most {
            return Err(Message::new("common.edit.too-many-waiting").arg(waiting));
        }
        Ok(())
    }

    /// What the history notes about an edit; `None` with `//fast`.
    fn recording(&self, bounds: BlockBox) -> Option<Recording> {
        let fast = self.session.with(|session| session.fast);
        if fast && self.settings.fast.mode == FastMode::NoHistory {
            return None;
        }
        let limits = match self.sender {
            Sender::Console | Sender::Player(_) => self.limits(),
            // They have no permissions, and nobody looks after what they leave on the disk.
            Sender::Block(..) | Sender::Entity(_) => self.settings.limits.of(|_| false),
        };
        Some(Recording {
            command: format!("{} {}", self.command.typed(), self.line)
                .trim_end()
                .to_owned(),
            bounds,
            keep: keep_limits(&limits),
        })
    }

    /// Where commands build that build "where you are": the place `/placement` has chosen.
    pub fn placement(&self, world: &str) -> Result<BlockPos, Failure> {
        let position = self.host.position();
        let place = self.session.with(|session| session.place(world, position));
        Ok(place?)
    }

    /// Orders an edit, if not too many wait already.
    pub fn edit(&self, region: Region, operation: Operation) -> Answer {
        self.may_wait(self.sender)?;
        let (region, operation) = self.transformed(region, operation)?;
        self.confirm_volume(region.shape.bounds().volume())?;
        Ok(Outcome::Edit(self.placed_edit(region, operation)?))
    }

    /// Lets an edit of so many blocks go on only after `//confirm`, if the settings say so.
    pub fn confirm_volume(&self, volume: u64) -> Result<(), Failure> {
        let asks_from = self.settings.confirm.blocks;
        // Command blocks have nobody who could answer.
        let can_answer = matches!(self.sender, Sender::Console | Sender::Player(_));
        if asks_from > 0 && volume > asks_from && can_answer {
            self.confirm(|| Message::new("common.edit.confirm").arg(grouped(volume)))?;
        }
        Ok(())
    }

    /// Whether the blocks around the edits of the sender react, as `//perf` or the settings say.
    fn updates(&self) -> Option<Updates> {
        let (fast, chosen) = self
            .session
            .with(|session| (session.fast, session.neighbors));
        let is_on = chosen.unwrap_or(self.settings.side_effects.neighbors);
        let is_off = fast && self.settings.fast.mode == FastMode::SideEffects;
        (is_on && !is_off).then_some(Updates::Changed)
    }

    /// The edit of a click. It goes first if it is small, and says nothing when all is well.
    pub fn click_edit(&self, region: Region, operation: Operation) -> Result<NewEdit, Failure> {
        let (region, operation) = self.transformed(region, operation)?;
        self.placed_click_edit(region, operation)
    }

    /// The same for an edit that the transform of the session has moved already.
    pub(crate) fn placed_click_edit(
        &self,
        region: Region,
        operation: Operation,
    ) -> Result<NewEdit, Failure> {
        Ok(NewEdit {
            urgency: urgency(region.shape.bounds(), &operation),
            is_quiet: true,
            ..self.placed_edit(region, operation)?
        })
    }

    /// An edit with the global transform and masks, the limits and the history of the sender. Ask
    /// [`may_wait`](Self::may_wait) before.
    pub fn new_edit(&self, region: Region, operation: Operation) -> Result<NewEdit, Failure> {
        let (region, operation) = self.transformed(region, operation)?;
        self.placed_edit(region, operation)
    }

    /// The region and the operation of an edit with the builds that its patterns place, moved by the
    /// transform of the session if it has one.
    fn transformed(
        &self,
        region: Region,
        operation: Operation,
    ) -> Result<(Region, Operation), Failure> {
        let (region, operation) = self.stamped(region, operation, LONGEST)?;
        match self.global_transform()? {
            Some(plan) => self.moved(region, operation, &plan),
            None => Ok((region, operation)),
        }
    }

    /// An edit whose blocks land where the operation says.
    fn placed_edit(&self, region: Region, operation: Operation) -> Result<NewEdit, Failure> {
        let (operation, kept_out) = self.under_global_masks(operation)?;
        Ok(NewEdit {
            kept_out,
            ..self.unmasked_edit(region, operation)
        })
    }

    /// The same without the global masks and transform, only for an edit that changes no blocks, for
    /// history and for the block a player is to stand on.
    pub fn unmasked_edit(&self, region: Region, operation: Operation) -> NewEdit {
        NewEdit {
            operation,
            entities: None,
            limit: Some(self.change_limit()).filter(|&limit| limit != UNLIMITED),
            generate: self.settings.chunks.generate_missing,
            outside: region.outside,
            urgency: Urgency::Bulk,
            is_quiet: false,
            drops: false,
            updates: self.updates(),
            recording: self.recording(region.shape.bounds()),
            tell: None,
            then: None,
            kept_out: KeptOut::default(),
            world: region.world,
        }
    }
}

/// Fails if an edit that may cover so many blocks at most is larger.
pub(crate) fn check_volume(volume: u64, most: u64) -> Result<(), Message> {
    if volume > most {
        let what = Message::new("common.edit.too-large");
        return Err(what.arg(grouped(volume)).arg(grouped(most)));
    }
    Ok(())
}

/// The part of a shape that lies inside the world, whatever its size.
pub(crate) fn inside(
    host: &dyn Host,
    world: String,
    shape: Arc<dyn Shape>,
) -> Result<Region, Message> {
    let Some(heights) = host.heights(&world) else {
        return Err(Message::new("common.edit.world-gone").arg(world));
    };
    let whole = shape.bounds();
    let (min, max) = (whole.min(), whole.max());
    if min.x.min(min.z) < -WORLD_EDGE || max.x.max(max.z) >= WORLD_EDGE {
        return Err(Message::new("common.edit.too-far"));
    }
    let inside = BlockBox::new(
        BlockPos::new(min.x, *heights.start(), min.z),
        BlockPos::new(max.x, *heights.end(), max.z),
    );
    let Some(bounds) = whole.intersection(&inside) else {
        return Err(Message::new("common.edit.all-outside"));
    };
    let outside = bounds != whole;
    let shape = if outside {
        Arc::new(Cut { shape, bounds })
    } else {
        shape
    };
    Ok(Region {
        world,
        shape,
        outside,
    })
}

/// How much history somebody with these limits keeps.
pub(crate) fn keep_limits(limits: &Limits) -> KeepLimits {
    KeepLimits {
        age_ms: limits.get(Limit::HistoryDays).saturating_mul(DAY_MS),
        bytes: limits.get(Limit::HistoryMb).saturating_mul(MB),
        edits: u64::MAX,
    }
}

/// Lets the edit of a command that a click ran go first if it is small.
pub fn hurry(edit: &mut NewEdit) {
    edit.urgency = urgency(edit.operation.bounds(), &edit.operation);
}

/// How soon it is the turn of an edit that a click ordered.
fn urgency(bounds: BlockBox, operation: &Operation) -> Urgency {
    let is_thin = || {
        let chunks = operation.chunks().map(|chunks| chunks.len());
        let heights = bounds.section_heights().count();
        chunks.is_some_and(|chunks| chunks.saturating_mul(heights) <= MOST_SECTIONS)
    };
    if bounds.volume() <= MOST_INTERACTIVE || is_thin() {
        Urgency::Interactive
    } else {
        Urgency::Bulk
    }
}

/// Whether the edits of the one `may` asks about leave out what a protection plugin does not allow.
/// `chosen` is what they have switched with `//wea`.
pub fn is_restricted(
    settings: &Settings,
    chosen: Option<bool>,
    may: impl Fn(&str) -> bool,
) -> bool {
    settings.protection.region_restrictions && !passes_regions(chosen, may)
}

/// Whether protected areas do not hold up the one `may` asks about.
pub fn passes_regions(chosen: Option<bool>, may: impl Fn(&str) -> bool) -> bool {
    match chosen {
        Some(false) => false,
        Some(true) => may(BYPASS_SWITCH) || may(BYPASS),
        None => may(BYPASS),
    }
}

/// What is told when an edit is over. `outside`: a part lay above or below the world.
pub fn finished(summary: &Summary, outside: bool, is_recorded: bool) -> Vec<Message> {
    let Some(first) = result(summary) else {
        return Vec::new();
    };
    let mut lines = vec![first];
    if let End::Failed(Broken::Formula(failure)) = &summary.end {
        let fault = Fault::new(failure.at.clone(), failure.what.clone().into());
        lines.push(fault.mark("=", &failure.text));
    }
    lines.extend(missing(summary));
    if outside {
        lines.push(Message::new("common.edit.outside"));
    }
    if !is_recorded && summary.changed > 0 {
        lines.push(Message::new("common.edit.no-history"));
    }
    lines
}

/// What is told when the edit of a click is over: only what went wrong. There is room for one line,
/// and what may not be edited matters more than what is not loaded.
pub fn finished_quietly(summary: &Summary) -> Option<Message> {
    if summary.end == End::Done {
        missing(summary).last()
    } else {
        result(summary)
    }
}

/// Whether an edit did all that was meant.
pub fn is_complete(summary: &Summary) -> bool {
    summary.end == End::Done
        && summary.left_out == 0
        && summary.not_loaded == 0
        && summary.unpaid.is_empty()
}

/// How an edit ended; `None` for one that was cancelled before it ran.
pub fn result(summary: &Summary) -> Option<Message> {
    let changed = grouped(summary.changed);
    Some(match &summary.end {
        End::Done => Message::new("common.edit.done")
            .arg(changed)
            .arg(seconds(summary.took_ns)),
        End::Cancelled if summary.took_ns == 0 => return None,
        End::Cancelled => Message::new("common.edit.cancelled").arg(changed),
        End::LimitReached => Message::new("common.edit.limit-reached")
            .arg(changed)
            .tone(Tone::Error),
        End::Stopped => Message::new("common.edit.stopped")
            .arg(changed)
            .tone(Tone::Error),
        End::Failed(failure) => Message::new("common.edit.failed")
            .arg(why(failure))
            .arg(changed)
            .tone(Tone::Error),
    })
}

/// What was left out though it was meant.
pub fn missing(summary: &Summary) -> impl Iterator<Item = Message> {
    let left_out = [
        ("common.edit.not-loaded", summary.not_loaded),
        ("common.edit.left-out", summary.left_out),
    ];
    let left_out = left_out.into_iter().filter(|&(_, count)| count > 0);
    let left_out =
        left_out.map(|(text, count)| Message::new(text).arg(grouped(count)).tone(Tone::Error));
    let unpaid = [
        ("common.edit.disallowed", Lack::Forbidden),
        ("common.edit.no-item", Lack::NoItem),
        ("common.edit.unpaid", Lack::Item),
    ];
    let unpaid = unpaid.map(|(text, why)| {
        let all = summary.unpaid.iter().filter(|one| one.why == why);
        let names = listed(all)?;
        Some(Message::new(text).arg(names).tone(Tone::Error))
    });
    left_out.chain(unpaid.into_iter().flatten())
}

/// The first of them with their numbers, and how many kinds more there are.
fn listed<'a>(all: impl Iterator<Item = &'a Missing>) -> Option<Message> {
    let mut names: Vec<_> = all
        .map(|one| {
            let name = Message::item(&*one.name);
            Message::join([grouped(one.count), Message::text(" "), name])
        })
        .collect();
    if names.is_empty() {
        return None;
    }
    let more = names.len().saturating_sub(MOST_LISTED);
    names.truncate(MOST_LISTED);
    if more > 0 {
        names.push(Message::text(format!("+{more}")));
    }
    Some(Message::listed(names))
}

/// Why an edit has failed, if it has.
pub fn problem(summary: &Summary) -> Option<Problem> {
    match &summary.end {
        End::Failed(failure) => Some(Problem::of("", why(failure))),
        _ => None,
    }
}

/// Why an edit could not go on.
pub(crate) fn why(failure: &Broken) -> Message {
    match failure {
        Broken::World(WorldError::Unloaded) => Message::new("common.edit.why.unloaded"),
        Broken::World(error) => Message::new("common.edit.why.refused").arg(error.to_string()),
        Broken::Record(RecordError::DiskFull) => Message::new("common.edit.why.disk-full"),
        Broken::Record(error) => Message::new("common.edit.why.no-history").arg(error.to_string()),
        Broken::Clipboard(reason) => Message::new("common.edit.why.clipboard").arg(reason.clone()),
        Broken::Formula(failure) => {
            Message::new("common.edit.why.formula").arg(failure.what.clone())
        }
        Broken::Builds(what) => Message::new("common.edit.why.builds").arg((**what).clone()),
        Broken::Foreign(fault) => Message::new("common.edit.why.foreign").arg(fault.text()),
        Broken::Panicked => Message::new("common.edit.why.bug"),
    }
}

/// What is shown while an edit runs. So many edits wait behind it.
pub fn progress(progress: &Progress, waiting: usize) -> Message {
    let percent = progress.done * 100 / progress.chunks.max(1);
    if progress.is_reading {
        return Message::new("common.edit.reading").arg(percent);
    }
    if progress.is_relighting {
        return Message::new("region.fixlighting.progress").arg(percent);
    }
    if progress.is_updating {
        return Message::new("common.edit.updating").arg(percent);
    }
    let tenths = (progress.running_ns / 100_000_000).max(1);
    let speed = grouped(progress.changed * 10 / tenths);
    let shown = if waiting == 0 {
        Message::new("common.edit.progress")
    } else {
        Message::new("common.edit.progress-waiting")
    };
    let shown = shown.arg(percent).arg(speed);
    if waiting == 0 {
        shown
    } else {
        shown.arg(waiting)
    }
}

/// How many there are, as the player's language writes it.
pub fn grouped(number: u64) -> Message {
    Message::count(number)
}

/// Tenths with one digit behind the point. More than fit into the number are never shown.
fn tenths(number: u64) -> Message {
    let number = u32::try_from(number).unwrap_or(u32::MAX);
    Message::decimal(f64::from(number) / 10.0, 1)
}

/// Seconds with one digit behind the point.
pub fn seconds(ns: u64) -> Message {
    tenths(ns.div_ceil(100_000_000))
}

/// A number of bytes, rounded up.
pub fn file_size(bytes: u64) -> Message {
    const MB: u64 = 1 << 20;
    let (number, unit) = if bytes < MB {
        (grouped(bytes.div_ceil(1024)), " KB")
    } else {
        (tenths((bytes * 10).div_ceil(MB)), " MB")
    };
    Message::join([number, Message::text(unit)])
}

#[cfg(test)]
mod tests {
    use souledit_core::common::shared;
    use souledit_core::expr::ExprErrorKind;

    use crate::testing::english;

    use super::*;

    #[test]
    fn a_setting_and_a_permission_lift_the_restrictions() {
        let mut settings = Settings::default();
        let (passes, switches) = (
            |node: &str| node == BYPASS,
            |node: &str| node == BYPASS_SWITCH,
        );
        for chosen in [None, Some(true), Some(false)] {
            assert!(is_restricted(&settings, chosen, |_| false), "{chosen:?}");
        }
        assert!(!is_restricted(&settings, None, passes));
        assert!(is_restricted(&settings, Some(false), passes));
        assert!(is_restricted(&settings, None, switches));
        assert!(!is_restricted(&settings, Some(true), switches));
        settings.protection.region_restrictions = false;
        assert!(!is_restricted(&settings, Some(false), |_| false));
    }

    #[test]
    fn file_sizes_are_rounded_up() {
        assert_eq!(
            [0, 1, 1025, 1 << 20, 1_600_000].map(|bytes| english(&file_size(bytes))),
            ["0 KB", "1 KB", "2 KB", "1.0 MB", "1.6 MB"]
        );
    }

    #[test]
    fn the_result_tells_what_is_missing() {
        let mut summary = Summary {
            end: End::Done,
            changed: 1_204_331,
            entities: 0,
            left_out: 0,
            not_loaded: 0,
            updated: 0,
            unpaid: Vec::new(),
            took_ns: 2_080_000_000,
        };
        let lines = |summary: &Summary, outside| -> Vec<String> {
            finished(summary, outside, true)
                .iter()
                .map(english)
                .collect()
        };
        assert_eq!(
            lines(&summary, false),
            ["1,204,331 blocks changed in 2.1 s."]
        );
        assert!(english(&finished(&summary, false, false)[1]).contains("//fast"));
        (summary.not_loaded, summary.left_out) = (2, 1_234);
        assert_eq!(lines(&summary, true).len(), 4);
        let quiet = finished_quietly(&summary).map(|line| english(&line));
        assert!(quiet.unwrap().starts_with("1,234 blocks were left out"));
        assert!(lines(&summary, false)[2].starts_with("1,234 blocks were left out"));
        summary.left_out = 0;
        let missing = |name: &str, count, why| Missing {
            name: name.into(),
            count,
            why,
        };
        summary.unpaid = (1..=11)
            .map(|count| missing("minecraft:stone", 1000 * count, Lack::Item))
            .chain([missing("minecraft:spawner", 2, Lack::NoItem)])
            .collect();
        let told = lines(&summary, false);
        assert!(told[2].contains(": 2 spawner"), "{told:?}");
        assert!(told[3].contains(": 1,000 stone, 2,000 stone"), "{told:?}");
        assert!(told[3].ends_with("10,000 stone, +1"), "{told:?}");
        assert!(!is_complete(&summary));
        summary.unpaid.clear();
        for failure in [
            Broken::World(WorldError::Unloaded),
            Broken::World(WorldError::Refused("x".to_owned())),
            Broken::Record(RecordError::DiskFull),
            Broken::Record(RecordError::TooLarge),
            Broken::Formula(shared::Mistake {
                text: "queryRel(200*y,0,0,0,0)".to_owned(),
                at: 0..23,
                what: ExprErrorKind::TooFar.text(),
            }),
            Broken::Foreign(shared::Fault {
                plugin: "my-terrain".to_owned(),
                what: shared::Wrong::Busy,
            }),
            Broken::Panicked,
        ] {
            summary.end = End::Failed(failure);
            let lines = lines(&summary, false);
            assert!(lines[0].contains("1,204,331"));
            assert!(lines.len() == 2 || lines[1].contains("queryRel(200*y,0,0,0,0) ← here"));
        }
        for end in [End::LimitReached, End::Stopped, End::Cancelled] {
            summary.end = end;
            assert!(lines(&summary, false)[0].contains("1,204,331"));
        }
        summary.took_ns = 0;
        assert_eq!(finished(&summary, false, false), []);
    }
}
