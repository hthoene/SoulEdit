//! `//frb`: takes back what somebody has changed around, whatever others have done there since.

use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;

use souledit_core::common::pos::BlockBox;
use souledit_core::engine::{End, Summary};
use souledit_core::history::{Found, Rollback, Whose};
use souledit_core::op::Operation;
use soulkit::arguments;
use soulkit::command::caller::Caller;
use soulkit::command::kind::Choice;
use soulkit::command::suggest::Offers;
use soulkit::command::{Fault, Kind, Optional, Required};
use soulkit::message::{Message, Tone};

use super::{now_ms, unusable};
use crate::age::Age;
use crate::edit::{finished, grouped};
use crate::session::{Ledger, Sender, name_of, read_uuid, uuid};
use crate::utility::nearby::{LENGTH, Place};
use crate::{Answer, Call, Command, NewEdit, Outcome, PlayerNames, SoulEdit, Task, Tell};

const EVERYBODY: &str = "*";
/// No player can be called so.
const CONSOLE: &str = "#console";
const IMPORT: &str = "#import";

/// Whose edits a line is about.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Who {
    Everybody,
    Console,
    /// A name or a UUID.
    Player(String),
    /// Nobody: the list of all edits is to be read.
    Import,
}

/// The argument for it.
#[derive(Clone, Copy, Debug)]
struct Whom;

impl Kind<SoulEdit> for Whom {
    type Value = Who;

    fn parse(&self, text: &str, _: &dyn Caller<SoulEdit>) -> Result<Who, Fault> {
        Ok(match text {
            EVERYBODY => Who::Everybody,
            text if text.eq_ignore_ascii_case(CONSOLE) => Who::Console,
            text if text.eq_ignore_ascii_case(IMPORT) => Who::Import,
            name => Who::Player(name.to_owned()),
        })
    }

    fn suggest(&self, caller: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
        for player in caller.players() {
            offers.add(&player.name);
        }
        for other in [EVERYBODY, CONSOLE, IMPORT] {
            offers.add(other);
        }
    }

    fn explain(&self) -> Message {
        Message::new("history.frb.who")
    }
}

arguments! {
    struct Input for SoulEdit {
        history: Option<()> = Optional(Choice(&[(&["history"], ())])),
        player: Who = Required(Whom),
        radius: Option<u32> = Optional(LENGTH),
        time: Option<u64> = Optional(Age),
    }
}

pub const COMMAND: Command = Command::with(&["/frb"], "souledit.history.rollback", |given, call| {
        // The word in front is for those who know it from elsewhere.
        let Input { history: _, player, radius, time } = Input::read(given)?;
        if player == Who::Import {
            return Ok(Outcome::now(Importing(Arc::clone(call.state.sessions.ledger()))));
        }
        let missing = |name: &str| Fault::end(Message::new("common.missing").arg(name));
        let radius = radius.ok_or_else(|| missing("radius"))?;
        let time_ms = time.ok_or_else(|| missing("time"))?;
        roll_back(call, player, radius, time_ms)
    })
.text("history.frb")
.takes(Input::PARAMS);

fn roll_back(call: &Call<'_>, player: Who, radius: u32, time_ms: u64) -> Answer {
    let whose = match player {
        Who::Everybody | Who::Import => Whose::Everybody,
        Who::Console => Whose::Session(name_of(Sender::Console)),
        Who::Player(name) => {
            let id = read_uuid(&name).or_else(|| call.host.names().id(&name));
            let id = id.ok_or_else(|| Message::new("history.frb.unknown-player").arg(name))?;
            Whose::Session(name_of(Sender::Player(id)))
        }
    };
    call.may_wait(call.sender)?;
    call.check_radius(radius.into())?;
    let place = Place::of(call)?;
    let cube = BlockBox::new(place.at, place.at).grown(radius.saturating_sub(1));
    let region = call.inside(place.world, Arc::new(cube))?;
    let sessions = &call.state.sessions;
    let tables = sessions.tables().ok_or_else(|| Message::new("common.starting"))?;
    let (state, world) = (Arc::clone(call.state), region.world.clone());
    let rollback = Rollback::new(
        Arc::clone(sessions.ledger()),
        tables,
        whose,
        (
            region.world.clone(),
            region.shape.bounds(),
            now_ms().saturating_sub(time_ms),
        ),
        move |time_ms| state.deleted.gone(&world, time_ms),
    );
    let found = rollback.found();
    // As for an undo, neither the global masks nor the most blocks of an edit count, and nothing
    // reacts to what comes back.
    let edit = call.unmasked_edit(region, Operation::Search(Box::new(rollback)));
    let is_recorded = edit.recording.is_some();
    Ok(Outcome::Edit(NewEdit {
        limit: None,
        updates: None,
        tell: Some(Tell::new(move |summary| about(&found, summary, is_recorded))),
        ..edit
    }))
}

/// What is told when it is over.
fn about(found: &Found, summary: &Summary, is_recorded: bool) -> Vec<Message> {
    let [edits, stays, unreadable] =
        [&found.edits, &found.stays, &found.unreadable].map(|count| count.load(Relaxed));
    let wrong = |text: &'static str| Message::new(text).tone(Tone::Error);
    if summary.end == End::Done && found.is_too_much.load(Relaxed) {
        return vec![wrong("history.frb.too-much")];
    }
    let mut lines = Vec::new();
    if summary.end == End::Done && edits == 0 {
        lines.push(wrong("history.frb.nothing"));
    } else {
        lines.extend(finished(summary, false, is_recorded));
        if summary.end == End::Done {
            let edits = Message::new("history.frb.edits").arg(grouped(edits));
            lines.push(edits.tone(Tone::Quiet));
        }
    }
    if stays > 0 {
        lines.push(Message::new("history.frb.stays").arg(grouped(stays)));
    }
    if unreadable > 0 {
        lines.push(wrong("history.frb.unreadable").arg(grouped(unreadable)));
    }
    lines
}

/// Whose an edit is, by the name of the session: for a line in a list, and for `//frb`.
pub fn owner(session: &str, names: &dyn PlayerNames) -> (Message, String) {
    if let Some(id) = read_uuid(session) {
        let name = names.name(id).unwrap_or_else(|| uuid(id));
        return (Message::text(&name), name);
    }
    if session == name_of(Sender::Console) {
        return (Message::new("general.status.console"), CONSOLE.to_owned());
    }
    // A command block or an entity; nobody can name them.
    (Message::text(session), EVERYBODY.to_owned())
}

/// Reads the list of all edits anew.
struct Importing(Arc<Ledger>);

impl Task for Importing {
    fn step(&mut self) -> Option<Vec<Message>> {
        let told = match self.0.import() {
            Ok(false) => return None,
            Ok(true) => Message::new("history.frb.imported"),
            Err(error) => unusable(&error.into()).tone(Tone::Error),
        };
        Some(vec![told])
    }

    fn progress(&self) -> Option<Message> {
        Some(Message::new("history.frb.importing"))
    }
}
