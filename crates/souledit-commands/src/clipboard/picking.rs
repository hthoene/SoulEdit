//! Which of several clipboards a paste takes, and how its blocks get there if they are still in a
//! file.

use std::sync::{Arc, Mutex, PoisonError};

use souledit_core::clipboard::{HeldClipboard, Missing, once_filled};
use souledit_core::common::pos::BlockPos;
use souledit_core::common::random::PositionRandom;
use souledit_core::engine::{End, Summary};
use souledit_core::op::Operation;
use soulkit::message::{Message, Tone};

use super::pasting::finished;
use crate::schematic::{Reading, Source, Unread};
use crate::session::{Clipboards, FromFile, Slot};
use crate::{Call, Failure, Tell};

/// The branch of random numbers that chooses one of several clipboards.
const PICK: u64 = 0x636c_6970;

/// The clipboard that a paste takes.
pub struct Picked {
    /// It, turned as it is to be pasted.
    pub held: HeldClipboard,
    /// What its owner calls it, if it is one of several.
    name: Option<String>,
    /// What reads its blocks.
    reading: Option<(Reading, Source)>,
    slot: Arc<Slot>,
    result: Arc<Mutex<Read>>,
}

/// What has become of the reading.
#[derive(Default)]
enum Read {
    /// It was not needed, or did not come to its end.
    #[default]
    Not,
    /// It is over; there may be something to tell about it.
    Done(Vec<Message>),
    /// There are no blocks.
    Failed(Message),
}

impl Picked {
    /// One of the clipboards, chosen by the random number of a block.
    pub fn new(
        call: &Call<'_>,
        all: &Clipboards,
        (random, at): (PositionRandom, BlockPos),
    ) -> Result<Self, Failure> {
        let pick = all.pick(random.branch(PICK).at(at));
        let is_missing = matches!(pick.held.clipboard.content(), Err(Missing::Pending));
        let reading = pick.file.map(|file: Arc<FromFile>| {
            if is_missing {
                let source = Source::new(call, call.state.room_for_copies())?;
                return Ok::<_, Failure>(Some((Reading::new(file), source)));
            }
            call.state.schematics.is_read(&file);
            Ok(None)
        });
        Ok(Self {
            held: pick.held,
            name: pick.key.map(|key| call.shelf().shown(&key).to_owned()),
            reading: reading.transpose()?.flatten(),
            slot: Arc::clone(&call.session),
            result: Arc::default(),
        })
    }

    /// What pastes it, after its blocks were read if they have to be.
    pub fn once_read(&mut self, paste: Operation) -> Operation {
        let Some((mut reading, source)) = self.reading.take() else {
            return paste;
        };
        let (result, slot) = (Arc::clone(&self.result), Arc::clone(&self.slot));
        let name = self.name.clone().unwrap_or_default();
        let fill = move || {
            let read = match reading.step(&source) {
                Ok(None) => return false,
                Ok(Some(remarks)) => Read::Done(remarks),
                Err(Unread::Now(what)) => Read::Failed(what),
                Err(Unread::Lost) => {
                    // The file of the session does not name it any more.
                    slot.change(|_| ());
                    let what = Message::new("clipboard.lost").arg(name.clone());
                    Read::Failed(what.tone(Tone::Error))
                }
            };
            *result.lock().unwrap_or_else(PoisonError::into_inner) = read;
            true
        };
        once_filled(Arc::clone(&self.held.clipboard), Box::new(fill), paste)
    }

    /// It alone, with its name and what reads its blocks if they are not there.
    pub fn apart(self) -> (HeldClipboard, String, Option<(Reading, Source)>) {
        (self.held, self.name.unwrap_or_default(), self.reading)
    }

    fn result(&self) -> Read {
        std::mem::take(&mut *self.result.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Which one it was, if there are several.
    pub fn named(&self) -> Option<Message> {
        let name = self.name.clone()?;
        Some(Message::new("clipboard.picked").arg(name).tone(Tone::Quiet))
    }

    /// What is told when the paste is over.
    pub fn finished(&self, summary: &Summary, outside: bool, is_recorded: bool) -> Vec<Message> {
        let remarks = match self.result() {
            Read::Failed(what) => return vec![what],
            Read::Done(remarks) => remarks,
            Read::Not => Vec::new(),
        };
        let mut lines = finished(&self.held, summary, outside, is_recorded);
        if summary.end == End::Done {
            lines.extend(self.named());
            lines.extend(remarks);
        }
        lines
    }

    /// The same for a click, which has room for one line. `None` if there is nothing to tell.
    pub fn tell(self) -> Option<Tell> {
        let name = self.named()?;
        Some(Tell::new(move |_| match self.result() {
            Read::Failed(what) => vec![what],
            _ => vec![name],
        }))
    }
}
