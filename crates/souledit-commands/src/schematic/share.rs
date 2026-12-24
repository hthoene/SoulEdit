//! `/schem share`: sends the clipboard as a file to a place of the operator, who answers with a
//! link.

use std::fs::File;
use std::io::Seek as _;
use std::sync::Arc;
use std::time::SystemTime;

use souledit_core::clipboard::{HeldClipboard, Missing, Room};
use souledit_core::common::biome::BiomeTable;
use souledit_core::common::state::StateTable;
use souledit_core::format::{Format, FormatError, SaveOrder, Saving};
use soulkit::arguments;
use soulkit::command::caller::Caller;
use soulkit::command::suggest::Offers;
use soulkit::command::{Fault, Kind, Optional, Preset};
use soulkit::message::{Click, Message, Tone};

use super::name::{FileName, SchematicName, with_extension};
use super::save::{Limited, is_full};
use super::{FormatName, GROUP, Running, told, writable};
use crate::clipboard::held;
use crate::session::Sender;
use crate::web::{Address, Transmission, WebError};
use crate::{Answer, Call, Command, Next, Outcome, SoulEdit, Task};

/// The name of a place to send files to.
#[derive(Debug)]
struct Destination;

impl Kind<SoulEdit> for Destination {
    type Value = String;

    fn parse(&self, text: &str, caller: &dyn Caller<SoulEdit>) -> Result<String, Fault> {
        let all = &caller.own().settings.web.destinations;
        if all.contains_key(text) {
            return Ok(text.to_owned());
        }
        let names: Vec<_> = all.keys().map(String::as_str).collect();
        let what = Message::new("common.not-in-list").arg(names.join(", "));
        Err(Fault::all(text, what))
    }

    /// Whatever is no format is meant as a place, so that a mistake is told as one.
    fn fits(&self, text: &str, caller: &dyn Caller<SoulEdit>) -> bool {
        let all = &caller.own().settings.web.destinations;
        all.contains_key(text) || (!all.is_empty() && Format::named(text).is_none())
    }

    fn suggest(&self, caller: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
        for name in caller.own().settings.web.destinations.keys() {
            offers.add(name);
        }
    }

    fn explain(&self) -> Message {
        Message::new("schematic.share.destination")
    }
}

arguments! {
    struct Input for SoulEdit {
        name: Option<SchematicName> = Optional(FileName),
        destination: Option<String> = Optional(Destination),
        format: String = Preset(FormatName, "sponge.3", "schem-share-format", "The format of the files that /schem share sends."),
    }
}

pub const COMMAND: Command = Command::with(&["share"], "souledit.schematic.share", |given, call| {
        let input = Input::read(given)?;
        share(call, input.name, input.destination.as_deref(), &input.format)
    })
.within(&GROUP)
.text("schematic.share")
.takes(Input::PARAMS);

/// Sends the clipboard to a place, or to the first one.
pub(super) fn share(
    call: &Call<'_>,
    name: Option<SchematicName>,
    destination: Option<&str>,
    format: &str,
) -> Answer {
    let format = Format::named(format).filter(|format| format.is_written());
    let format = format.ok_or_else(|| Message::new("schematic.save.only-read").arg(writable()))?;
    let running = call.state.schematics.begin(call.sender)?;
    let to = Transmission::new(call, destination, &running)?;
    let held = held(call)?;
    let context = call.context()?;
    // A copy fills it that may still wait for its turn.
    let is_coming = matches!(held.clipboard.content(), Err(Missing::Pending));
    if is_coming {
        call.may_wait(call.sender)?;
    }
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    let time_ms = now.map_or(0, |now| i64::try_from(now.as_millis()).unwrap_or(i64::MAX));
    let name = match name {
        Some(name) => name.text().rsplit('/').next().unwrap_or_default().to_owned(),
        None => format!("{}-{time_ms}", whose(call)),
    };
    let begin = Begin {
        held,
        states: Arc::clone(&context.states),
        biomes: Arc::clone(&context.biomes),
        time_ms,
        room: call.state.room_for_copies(),
    };
    Ok(Outcome::Work {
        task: Box::new(Packing {
            parcel: Some(Parcel {
                name: with_extension(&name, format),
                format,
                to,
                running,
            }),
            stage: Stage::Begin(Box::new(begin)),
        }),
        after_edits: is_coming,
    })
}

/// The name of the sender, for that of the file.
fn whose(call: &Call<'_>) -> String {
    let name = match call.sender {
        Sender::Player(id) => call.host.names().name(id),
        _ => None,
    };
    name.unwrap_or_else(|| "server".to_owned())
}

/// What is sent, and where to.
struct Parcel {
    /// With extension.
    name: String,
    format: &'static Format,
    to: Transmission,
    running: Running,
}

/// A clipboard on its way into a file.
struct Packing {
    /// Until it is packed.
    parcel: Option<Parcel>,
    stage: Stage,
}

struct Begin {
    held: HeldClipboard,
    states: Arc<StateTable>,
    biomes: Arc<BiomeTable>,
    time_ms: i64,
    room: Room,
}

enum Stage {
    Begin(Box<Begin>),
    Write(Box<Saving>, Arc<File>),
    Done(File),
    Over,
}

impl Packing {
    /// Goes on for a millisecond or less; `true` once the file is there.
    fn go_on(&mut self) -> Result<bool, Message> {
        let Some(parcel) = &self.parcel else {
            return Ok(true);
        };
        parcel.running.check()?;
        let wrong = |error: &FormatError| match error {
            FormatError::Io(error) if error.get_ref().is_some_and(is_full) => {
                parcel.to.told(&WebError::TooLarge)
            }
            _ => told(error),
        };
        let disk = |error| parcel.to.told(&WebError::Disk(error));
        self.stage = match std::mem::replace(&mut self.stage, Stage::Over) {
            Stage::Begin(begin) => {
                let file = Arc::new(parcel.to.file().map_err(disk)?);
                let saving = Saving::new(SaveOrder {
                    file: Box::new(Limited {
                        file: Arc::clone(&file),
                        left: parcel.to.most_bytes(),
                    }),
                    format: parcel.format,
                    held: begin.held,
                    states: begin.states,
                    biomes: begin.biomes,
                    time_ms: begin.time_ms,
                    room: begin.room,
                });
                Stage::Write(Box::new(saving.map_err(|error| wrong(&error))?), file)
            }
            Stage::Write(mut saving, file) => {
                let Some(written) = saving.step().map_err(|error| wrong(&error))? else {
                    self.stage = Stage::Write(saving, file);
                    return Ok(false);
                };
                drop((written, saving));
                match Arc::into_inner(file) {
                    Some(mut file) => {
                        file.rewind().map_err(disk)?;
                        Stage::Done(file)
                    }
                    None => Stage::Over,
                }
            }
            done => {
                self.stage = done;
                return Ok(true);
            }
        };
        Ok(false)
    }
}

impl Task for Packing {
    fn step(&mut self) -> Option<Vec<Message>> {
        match self.go_on() {
            Ok(false) => None,
            Ok(true) => Some(Vec::new()),
            Err(what) => {
                self.stage = Stage::Over;
                Some(vec![what.tone(Tone::Error)])
            }
        }
    }

    fn next(&mut self) -> Option<Next> {
        let Stage::Done(file) = std::mem::replace(&mut self.stage, Stage::Over) else {
            return None;
        };
        let sending = Sending {
            parcel: self.parcel.take()?,
            file: Some(file),
            answer: None,
        };
        Some(Box::new(move |_| Outcome::now(sending)))
    }
}

/// A file on its way to the operator's place.
struct Sending {
    parcel: Parcel,
    file: Option<File>,
    answer: Option<Result<String, Message>>,
}

impl Sending {
    fn told(&mut self) -> Result<Message, Message> {
        let Parcel {
            name, to, running, ..
        } = &self.parcel;
        running.check()?;
        // Nobody has waited: there is no thread for it.
        let answer = self.answer.take();
        let answer = answer.unwrap_or_else(|| Err(to.told(&WebError::Unreachable)))?;
        // Players are to click on it, so it has to be an address and nothing else.
        let link = Address::parse(answer.trim()).map_err(|_| to.told(&WebError::Cut))?;
        let link = link.to_string();
        let shown = Message::text(link.clone()).tone(Tone::Command);
        let done = Message::new("schematic.share.done").arg(name.clone());
        Ok(done.arg(shown.click(Click::Open(link))))
    }
}

impl Task for Sending {
    fn waits(&self) -> bool {
        self.file.is_some()
    }

    fn wait(&mut self, show: &mut dyn FnMut(Message)) {
        if let Some(file) = self.file.take() {
            let Parcel {
                name, format, to, ..
            } = &self.parcel;
            show(Message::new("schematic.share.sending"));
            self.answer = Some(to.send(name.clone(), format.name(), file));
        }
    }

    fn step(&mut self) -> Option<Vec<Message>> {
        Some(vec![self.told().unwrap_or_else(|what| what)])
    }
}
