//! `/tool inspect`: tells which edits have changed a block.

use std::sync::Arc;

use souledit_core::common::pos::BlockPos;
use souledit_core::history::{Folder, Inspection, Page, Touch};
use soulkit::arguments;
use soulkit::command::Setting;
use soulkit::command::kind::PAGE;
use soulkit::message::{Click, Message, Tone};

use super::{GROUP, Tool, Use, bind};
use crate::history::{age, now_ms, owner, unusable};
use crate::selection::shown;
use crate::session::Inspected;
use crate::{Answer, Call, Command, Outcome, PlayerNames, SoulEdit, Task};

arguments! {
    struct Input for SoulEdit {
        page: Option<usize> = Setting('p', PAGE),
    }
}

pub const TOOL: Tool = Tool::new(
    Command::with(&["inspect"], "souledit.tool.inspect", |given, call| {
        let Some(page) = Input::read(given)?.page else {
            return bind(given, call);
        };
        let last = call.session.with(|session| session.inspected.clone());
        let last = last.ok_or_else(|| Message::new("tool.inspect.no-block"))?;
        ask(call, last.world, last.at, page)
    })
    .within(&GROUP)
    .familiar(&["/inspect"])
    .text("tool.inspect")
    .takes(Input::PARAMS)
    .player(),
    |_, _| Ok(()),
)
.right(Use::Near(|_, call, clicked| {
    ask(call, clicked.world.clone(), clicked.at, 1)
}))
.left(Use::Near(|_, call, clicked| {
    let free = clicked.at.offset(clicked.side.offset());
    ask(call, clicked.world.clone(), free, 1)
}));

/// Looks for the edits off the tick. A click while the answer to the last one is on its way does
/// nothing.
fn ask(call: &Call<'_>, world: String, at: BlockPos, page: usize) -> Answer {
    let sessions = &call.state.sessions;
    let tables = sessions.tables();
    let tables = tables.ok_or_else(|| Message::new("common.starting"))?;
    let running = Arc::new(());
    let is_busy = call.session.change(|session| {
        let last = session.inspected.as_ref();
        let is_busy = last.is_some_and(|last| last.running.strong_count() > 0);
        if !is_busy {
            let (world, running) = (world.clone(), Arc::downgrade(&running));
            session.inspected = Some(Inspected { world, at, running });
        }
        is_busy
    });
    if is_busy {
        return Ok(Outcome::nothing());
    }
    let lines = call.settings.tools.inspect_lines as usize;
    let pages = ((page - 1).saturating_mul(lines), lines);
    let ledger = Arc::clone(sessions.ledger());
    Ok(Outcome::now(Inspecting {
        inspection: Inspection::new(ledger, tables, (world, at), pages),
        names: call.host.names(),
        at,
        page,
        radius: call.settings.tools.inspect_radius,
        _running: running,
    }))
}

struct Inspecting {
    inspection: Inspection<Folder>,
    names: Arc<dyn PlayerNames>,
    at: BlockPos,
    page: usize,
    /// Of the `//frb` that is filled in.
    radius: u32,
    /// Tells the session that this is not over.
    _running: Arc<()>,
}

impl Task for Inspecting {
    fn step(&mut self) -> Option<Vec<Message>> {
        match self.inspection.step() {
            Ok(None) => None,
            Ok(Some(page)) => Some(self.tell(&page)),
            Err(error) => Some(vec![unusable(&error).tone(Tone::Error)]),
        }
    }

    fn progress(&self) -> Option<Message> {
        Some(Message::new("history.frb.importing"))
    }
}

impl Inspecting {
    fn tell(&self, page: &Page) -> Vec<Message> {
        let at = Message::from(shown(self.at)).tone(Tone::Place);
        let mut lines = Vec::new();
        if page.touches.is_empty() {
            lines.push(Message::new(if self.page > 1 {
                "tool.inspect.no-more"
            } else {
                "tool.inspect.nothing"
            }).arg(at));
        } else {
            lines.push(Message::new("tool.inspect.title").arg(at).heading());
            let now = now_ms();
            lines.extend(page.touches.iter().map(|touch| self.line(touch, now)));
        }
        if page.unreadable > 0 {
            let what = Message::new("tool.inspect.unreadable").arg(page.unreadable);
            lines.push(what.tone(Tone::Error));
        }
        if page.has_more {
            let next = format!("/tool inspect -p {}", self.page + 1);
            let click = Click::Run(next.clone());
            let next = Message::text(next).tone(Tone::Command).click(click);
            lines.push(Message::new("tool.inspect.more").arg(next).tone(Tone::Quiet));
        }
        lines
    }

    fn line(&self, touch: &Touch, now: u64) -> Message {
        let ms = now.saturating_sub(touch.time_ms);
        let (whose, named) = owner(&touch.session, &*self.names);
        let short = |state: &str| Message::text(state.replace("minecraft:", "")).tone(Tone::Value);
        Message::new("tool.inspect.line")
            .arg(age(ms))
            .arg(whose.tone(Tone::Accent))
            .arg(short(&touch.before))
            .arg(short(&touch.after))
            .arg(Message::text(&touch.command))
            .tone(Tone::Neutral)
            .click(Click::Suggest(format!(
                "//frb {named} {} {}",
                self.radius,
                reaching(ms)
            )))
    }
}

/// A time for `//frb` that still reaches an edit so long ago when somebody has read the line.
fn reaching(ms: u64) -> String {
    let minutes = ms / 60_000 + 5;
    match minutes {
        0..120 => format!("{minutes}m"),
        120..2_880 => format!("{}h", minutes.div_ceil(60)),
        _ => format!("{}d", minutes.div_ceil(1_440)),
    }
}
