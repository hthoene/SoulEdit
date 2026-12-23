//! What commands that change the world have in common: the region they work in, their limits, and
//! what is told about an edit.

use std::sync::Arc;

use souledit_core::common::pos::{BlockBox, BlockPos, SectionPos};
use souledit_core::common::section::BlockSet;
use souledit_core::common::shape::Shape;
use souledit_core::engine::{End, Failure as Broken, Progress, RecordError, Summary};
use souledit_core::op::Operation;
use souledit_core::world::WorldError;

use crate::common::fault::Fault;
use crate::common::message::{Message, Tone};
use crate::limits::{Limit, UNLIMITED};
use crate::{Answer, Call, Failure, NewEdit, Outcome};

/// The world ends this far from its middle along x and z.
const WORLD_EDGE: i32 = 30_000_000;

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
struct Cut {
    shape: Arc<dyn Shape>,
    bounds: BlockBox,
}

impl Shape for Cut {
    fn bounds(&self) -> BlockBox {
        self.bounds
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
        let world = self.world()?;
        let shape = self
            .session
            .with(|session| session.selections.shape(&world))?;
        self.region_of(world, shape)
    }

    /// A shape as the region of an edit, if it may be that large and lies inside the world.
    pub fn region_of(&self, world: String, shape: Arc<dyn Shape>) -> Result<Region, Failure> {
        let Some(heights) = self.host.heights(&world) else {
            return Err(Message::new("common.edit.world-gone").arg(world).into());
        };
        let whole = shape.bounds();
        let (min, max) = (whole.min(), whole.max());
        if min.x.min(min.z) < -WORLD_EDGE || max.x.max(max.z) >= WORLD_EDGE {
            return Err(Message::new("common.edit.too-far").into());
        }
        let inside = BlockBox::new(
            BlockPos::new(min.x, *heights.start(), min.z),
            BlockPos::new(max.x, *heights.end(), max.z),
        );
        let Some(bounds) = whole.intersection(&inside) else {
            return Err(Message::new("common.edit.all-outside").into());
        };
        let (volume, most) = (bounds.volume(), self.limits().get(Limit::Volume));
        if volume > most {
            let what = Message::new("common.edit.too-large");
            return Err(what.arg(grouped(volume)).arg(grouped(most)).into());
        }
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

    /// Orders an edit, if not too many wait already.
    pub fn edit(&self, region: Region, operation: Operation) -> Answer {
        let most = self.limits().get(Limit::Waiting);
        let waiting = self.host.waiting();
        if u64::try_from(waiting).unwrap_or(UNLIMITED) >= most {
            let what = Message::new("common.edit.too-many-waiting");
            return Err(what.arg(waiting).into());
        }
        Ok(Outcome::Edit(NewEdit {
            world: region.world,
            operation,
            limit: Some(self.change_limit()).filter(|&limit| limit != UNLIMITED),
            outside: region.outside,
        }))
    }
}

/// What is told when an edit is over.
pub fn finished(summary: &Summary, outside: bool) -> Vec<Message> {
    let changed = grouped(summary.changed);
    let first = match &summary.end {
        End::Done => Message::new("common.edit.done")
            .arg(changed)
            .arg(seconds(summary.took_ns)),
        // One that never ran.
        End::Cancelled if summary.took_ns == 0 => return Vec::new(),
        End::Cancelled => Message::new("common.edit.cancelled").arg(changed),
        End::LimitReached => Message::new("common.edit.limit-reached")
            .arg(changed)
            .tone(Tone::Error),
        End::Stopped => Message::new("common.edit.stopped").arg(changed),
        End::Failed(failure) => Message::new("common.edit.failed")
            .arg(why(failure))
            .arg(changed)
            .tone(Tone::Error),
    };
    let mut lines = vec![first];
    if let End::Failed(Broken::Formula(failure)) = &summary.end {
        let fault = Fault::new(failure.at.clone(), failure.what.clone().into());
        lines.push(fault.mark("=", &failure.text));
    }
    if summary.not_loaded > 0 {
        let what = Message::new("common.edit.not-loaded").arg(grouped(summary.not_loaded));
        lines.push(what.tone(Tone::Error));
    }
    if outside {
        lines.push(Message::new("common.edit.outside").tone(Tone::Quiet));
    }
    lines
}

fn why(failure: &Broken) -> Message {
    match failure {
        Broken::World(WorldError::Unloaded) => Message::new("common.edit.why.unloaded"),
        Broken::World(error) => Message::new("common.edit.why.refused").arg(error.to_string()),
        Broken::Record(RecordError::DiskFull) => Message::new("common.edit.why.disk-full"),
        Broken::Record(error) => Message::new("common.edit.why.no-history").arg(error.to_string()),
        Broken::Formula(failure) => {
            Message::new("common.edit.why.formula").arg(failure.what.clone())
        }
        Broken::Panicked => Message::new("common.edit.why.bug"),
    }
}

/// What is shown while an edit runs. So many edits wait behind it.
pub fn progress(progress: &Progress, waiting: usize) -> Message {
    let percent = progress.done * 100 / progress.chunks.max(1);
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

/// A number with a comma between groups of three digits.
pub fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut out = String::with_capacity(digits.len() * 4 / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

fn seconds(ns: u64) -> String {
    let tenths = ns.div_ceil(100_000_000);
    format!("{}.{}", tenths / 10, tenths % 10)
}

#[cfg(test)]
mod tests {
    use souledit_core::common::shared;
    use souledit_core::expr::ExprErrorKind;

    use crate::testing::english;

    use super::*;

    #[test]
    fn the_result_tells_what_is_missing() {
        let mut summary = Summary {
            end: End::Done,
            changed: 1_204_331,
            not_loaded: 0,
            took_ns: 2_080_000_000,
        };
        let lines = |summary: &Summary, outside| -> Vec<String> {
            finished(summary, outside).iter().map(english).collect()
        };
        assert_eq!(
            lines(&summary, false),
            ["1,204,331 blocks changed in 2.1 s."]
        );
        summary.not_loaded = 2;
        assert_eq!(lines(&summary, true).len(), 3);
        for failure in [
            Broken::World(WorldError::Unloaded),
            Broken::World(WorldError::Refused("x".to_owned())),
            Broken::Record(RecordError::DiskFull),
            Broken::Record(RecordError::TooLarge),
            Broken::Formula(shared::Failure {
                text: "queryRel(200*y,0,0,0,0)".to_owned(),
                at: 0..23,
                what: ExprErrorKind::TooFar.text(),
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
        assert_eq!(finished(&summary, false), []);
    }
}
