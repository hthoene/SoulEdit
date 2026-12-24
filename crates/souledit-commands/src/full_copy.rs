//! What `#fullcopy` in a pattern needs besides the pattern: which builds it means, reading them, and the
//! limits. [`Call::stamped`] puts the builds into the edit, in one place for commands, tools and brushes.

#[cfg(test)]
mod tests;

use std::collections::VecDeque;
use std::sync::Arc;

use souledit_core::clipboard::HeldClipboard;
use souledit_core::common::pos::BlockPos;
use souledit_core::op::{NamedBuilds, Operation, Stamp, StampError, Stamper};
use souledit_core::parse::MAX_DISTANCE;
use souledit_core::transform::Transform as _;
use soulkit::command::{Caller, Offers};
use soulkit::message::{Message, Tone};

use crate::clipboard::picking::Picked;
use crate::edit::{Region, grouped};
use crate::limits::Limit;
use crate::schematic::{Reading, Running, SchematicName, Several, Source, Unread};
use crate::web::{Address, Incoming, Origin};
use crate::{Answer, Call, Failure, Next, Outcome, SoulEdit, Task};

/// The most blocks a build may have along each axis.
pub(crate) const LONGEST: u32 = 128;

/// The most web addresses in the patterns of an edit: each is a file on the disk until it is read.
const MOST_ADDRESSES: usize = 8;

/// Reads schematics by their names, as `/schem load` does.
const READS: &str = "souledit.schematic.load";

/// The builds of one stamp.
enum Wanted {
    /// They are there.
    Ready(Arc<[HeldClipboard]>),
    /// One of several clipboards, whose blocks are still in its file.
    Clipboard(HeldClipboard, String, Box<(Reading, Source)>),
    /// A file or a folder.
    Files(Arc<NamedBuilds>, Box<Several>),
    /// A file from the web, which is there before the edit begins.
    Fetched(Arc<NamedBuilds>),
}

impl Wanted {
    /// Goes on for a millisecond or two; answers the builds once they are there.
    fn step(&mut self) -> Result<Option<Arc<[HeldClipboard]>>, Message> {
        let builds = match self {
            Self::Ready(builds) => Arc::clone(builds),
            Self::Clipboard(held, name, reading) => match reading.0.step(&reading.1) {
                Ok(None) => return Ok(None),
                Ok(Some(_)) => [held.clone()].into(),
                Err(Unread::Now(what)) => return Err(what),
                Err(Unread::Lost) => {
                    return Err(Message::new("clipboard.lost").arg(std::mem::take(name)));
                }
            },
            // The same name may stand in the text twice.
            Self::Files(named, several) => match named.get() {
                Some(builds) => builds,
                None if several.step()? => {
                    let done = std::mem::take(&mut several.done);
                    named.fill(done.into_iter().map(|(_, held)| held).collect());
                    return Ok(named.get());
                }
                None => return Ok(None),
            },
            Self::Fetched(named) => {
                let missing = || Message::new("clipboard.full-copy.not-here");
                named.get().ok_or_else(missing)?
            }
        };
        Ok(Some(builds))
    }
}

/// Builds on their way from web addresses, for a task that [`wait`](Self::wait)s before its first step.
#[derive(Default)]
pub(crate) struct Fetching {
    coming: VecDeque<(Arc<NamedBuilds>, Several)>,
    /// That commands stayed out of a file.
    pub remarks: Vec<Message>,
}

impl Fetching {
    /// Checks that the sender may load all of them.
    pub fn new(
        call: &Call<'_>,
        missing: Vec<Arc<NamedBuilds>>,
        running: &Running,
    ) -> Result<Self, Failure> {
        if missing.len() > MOST_ADDRESSES {
            let many = Message::new("clipboard.full-copy.many-addresses");
            return Err(many.arg(MOST_ADDRESSES).into());
        }
        let coming = missing.into_iter().map(|named| {
            let from = Incoming::new(call, Origin::parse(&named.name)?, call.shelf(), running)?;
            Ok((named, Several::new(call, from)?))
        });
        Ok(Self {
            coming: coming.collect::<Result<_, Failure>>()?,
            remarks: Vec::new(),
        })
    }

    /// Whether there is something to wait for.
    pub fn is_away(&self) -> bool {
        !self.coming.is_empty()
    }

    /// Fetches one after the other, until one does not come.
    pub fn wait(&mut self, show: &mut dyn FnMut(Message)) {
        self.coming
            .iter_mut()
            .all(|(_, several)| several.wait(show));
    }

    /// Goes on with the reading for a millisecond or two; `true` once all builds are there.
    pub fn step(&mut self) -> Result<bool, Message> {
        if let Some((named, several)) = self.coming.front_mut()
            && several.step()?
        {
            let done = std::mem::take(&mut several.done);
            named.fill(done.into_iter().map(|(_, held)| held).collect());
            self.remarks.append(&mut several.remarks);
            self.coming.pop_front();
        }
        Ok(self.coming.is_empty())
    }

    /// How far the upgrade of an old file is.
    pub fn progress(&self) -> Option<Message> {
        self.coming
            .front()
            .and_then(|(_, several)| several.progress())
    }
}

/// Fetches builds, then does what they are for.
struct Before {
    running: Running,
    fetching: Fetching,
    then: Option<Outcome>,
    is_there: bool,
}

impl Task for Before {
    fn waits(&self) -> bool {
        self.fetching.is_away()
    }

    fn wait(&mut self, show: &mut dyn FnMut(Message)) {
        self.fetching.wait(show);
    }

    fn step(&mut self) -> Option<Vec<Message>> {
        let result = self.running.check().and_then(|()| self.fetching.step());
        match result {
            Ok(false) => None,
            Ok(true) => {
                self.is_there = true;
                Some(std::mem::take(&mut self.fetching.remarks))
            }
            Err(what) => Some(vec![what.tone(Tone::Error)]),
        }
    }

    fn progress(&self) -> Option<Message> {
        self.fetching.progress()
    }

    fn next(&mut self) -> Option<Next> {
        let then = self.then.take().filter(|_| self.is_there)?;
        Some(Box::new(move |_| then))
    }
}

/// Whether a pattern in a text places whole builds.
pub(crate) fn names_builds(text: &str) -> bool {
    text.to_ascii_lowercase().contains("#fullcopy")
}

/// Offers schematics while the name behind `#fullcopy[` is typed.
pub(crate) fn offer(caller: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
    const OPEN: &str = "#fullcopy[";
    let typed = offers.typed.to_ascii_lowercase();
    let Some(from) = typed.rfind(OPEN).map(|at| at + OPEN.len()) else {
        return;
    };
    let name = &offers.typed[from..];
    if name.contains([']', '[']) || !caller.may(READS) {
        return;
    }
    if let Some(shelf) = &caller.own().shelf {
        offers.from(from);
        for name in shelf.beginning_with(name, false) {
            offers.add(&name);
        }
    }
}

impl Call<'_> {
    /// The builds from web addresses that the edit so far lacks. Whoever takes them fetches them.
    pub(crate) fn take_missing(&self) -> Vec<Arc<NamedBuilds>> {
        self.missing.take()
    }

    /// What a command or click does, after the builds from web addresses are there that it lacks.
    /// Where it works is decided already.
    pub(crate) fn once_fetched(&self, outcome: Outcome) -> Answer {
        let missing = self.take_missing();
        if missing.is_empty() {
            return Ok(outcome);
        }
        let running = self.state.schematics.begin(self.sender)?;
        let fetching = Fetching::new(self, missing, &running)?;
        Ok(Outcome::now(Before {
            running,
            fetching,
            then: Some(outcome),
            is_there: false,
        }))
    }

    /// The region and the operation of an edit, with whole builds in place of the stamps of its patterns
    /// if it has some: at most `longest` blocks along each axis.
    pub(crate) fn stamped(
        &self,
        region: Region,
        operation: Operation,
        longest: u32,
    ) -> Result<(Region, Operation), Failure> {
        let Some(context) = self.host.own().context.as_ref() else {
            return Ok((region, operation));
        };
        let stamps = context.take_stamps();
        if stamps.is_empty() {
            return Ok((region, operation));
        }
        if operation.reach().in_order {
            return Err(Message::new("clipboard.full-copy.in-order").into());
        }
        let Some(heights) = self.host.heights(&region.world) else {
            let gone = Message::new("common.edit.world-gone");
            return Err(gone.arg(region.world).into());
        };
        let wanted = stamps.iter().map(|stamp| self.wanted(stamp));
        let mut wanted = wanted.collect::<Result<VecDeque<_>, _>>()?;
        let is_there = |wanted: &Wanted| matches!(wanted, Wanted::Ready(_));
        let are_there = wanted.iter().all(is_there);
        let most = self.limits().get(Limit::Volume);
        let (states, shared) = (Arc::clone(&context.states), Arc::clone(&context.shared));
        let mut stamps = stamps.into_iter();
        let mut ready = Vec::new();
        let mut read = move || {
            if let Some(next) = wanted.front_mut() {
                if let Some(builds) = next.step()? {
                    wanted.pop_front();
                    ready.extend(stamps.next().map(|stamp| (stamp, builds)));
                }
                return Ok(None);
            }
            let too_many = Message::new("clipboard.full-copy.too-many").arg(grouped(most));
            let limits = (longest, (most, too_many));
            let stamper = Stamper::new(&ready, limits, &states, Arc::clone(&shared));
            stamper.map(Some).map_err(why)
        };
        let bounds = region.shape.bounds();
        if !are_there {
            // How far they reach is not known yet.
            let target = Arc::new(bounds.grown(MAX_DISTANCE.unsigned_abs()));
            let target = self.inside(region.world, target)?;
            let within = (target.shape.bounds(), heights);
            let shared = Arc::clone(&context.shared);
            let operation = operation.stamped_once_read(Box::new(read), within, shared);
            let outside = region.outside;
            return Ok((Region { outside, ..target }, operation));
        }
        let stamper = loop {
            if let Some(stamper) = read()? {
                break stamper;
            }
        };
        let target = self.inside(region.world, Arc::new(stamper.target(&bounds)))?;
        let outside = region.outside || target.outside;
        let operation = operation.stamped(stamper, &heights);
        Ok((Region { outside, ..target }, operation))
    }

    fn wanted(&self, stamp: &Stamp) -> Result<Wanted, Failure> {
        let Some(named) = &stamp.from else {
            let all = self.clipboards();
            let all = all.ok_or_else(|| Message::new("clipboard.empty"))?;
            let here = BlockPos::new(0, 0, 0);
            let (held, name, reading) = Picked::new(self, &all, (stamp.random, here))?.apart();
            return Ok(match reading {
                Some(reading) => Wanted::Clipboard(held, name, Box::new(reading)),
                None => Wanted::Ready([held].into()),
            });
        };
        if let Some(builds) = named.get() {
            return Ok(Wanted::Ready(builds));
        }
        if !self.host.may(READS) {
            return Err(Message::new("clipboard.full-copy.no-files").into());
        }
        if Address::is_meant(&named.name) {
            let mut missing = self.missing.borrow_mut();
            // The same address may stand in the text twice.
            if !missing.iter().any(|other| Arc::ptr_eq(other, named)) {
                missing.push(Arc::clone(named));
            }
            return Ok(Wanted::Fetched(Arc::clone(named)));
        }
        let name = named.name.strip_suffix('/').unwrap_or(&named.name);
        let from = Incoming::Here(self.shelf(), SchematicName::parse(name)?);
        let several = Several::new(self, from)?;
        Ok(Wanted::Files(Arc::clone(named), Box::new(several)))
    }
}

/// Why builds cannot be placed.
fn why(error: StampError) -> Message {
    match error {
        StampError::TooLarge(most) => Message::new("clipboard.full-copy.too-large").arg(most),
        StampError::TooFar => Message::new("clipboard.full-copy.too-far").arg(MAX_DISTANCE),
    }
}
