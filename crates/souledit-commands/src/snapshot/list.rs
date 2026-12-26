//! `/snapshot list`: lists the snapshots of the world.

use std::sync::Arc;
use std::time::Duration;

use jiff::Timestamp;
use souledit_core::snapshot::Choice;
use soulkit::arguments;
use soulkit::command::Setting;
use soulkit::command::kind::PAGE;
use soulkit::command::page::page;
use soulkit::message::{Click, Message, Tone};

use super::looking::look;
use super::{GROUP, passed_over, shown};
use crate::session::ListedSnapshots;
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        page: Option<usize> = Setting('p', PAGE),
    }
}

pub const COMMAND: Command = Command::with(&["list"], "souledit.snapshot.list", |given, call| {
        let input = Input::read(given)?;
        let (slot, world) = (Arc::clone(&call.session), call.world()?);
        let command = call.command.typed();
        look(call, |_| Ok(Choice::All), move |found, zone| {
            let mut lines: Vec<_> = passed_over(&found.damaged).into_iter().collect();
            if found.snapshots.is_empty() {
                lines.push(Message::new("snapshot.none").tone(Tone::Error));
                return lines;
            }
            let all = Arc::new(found.snapshots);
            let listed = ListedSnapshots { world, all: Arc::clone(&all) };
            slot.change(|session| session.listed_snapshots = Some(listed));
            let now = Timestamp::now().as_millisecond();
            let rows: Vec<_> = (1_usize..).zip(all.iter()).collect();
            let title = Message::new("snapshot.list.title").arg(rows.len());
            let page = page(title, &rows, input.page, &command, |(number, snapshot)| {
                let passed = now.saturating_sub(snapshot.time.as_millisecond());
                Message::new("snapshot.list.line")
                    .arg(*number)
                    .arg(Message::text(&snapshot.name).tone(Tone::Accent))
                    .arg(shown(snapshot.time, zone))
                    .arg(Message::ago(Duration::from_millis(u64::try_from(passed).unwrap_or(0))))
                    .click(Click::Suggest(format!("/snapshot use {}", snapshot.name)))
            });
            lines.extend(page.unwrap_or_else(|fault| vec![fault.what.tone(Tone::Error)]));
            lines
        })
    })
.within(&GROUP)
.text("snapshot.list")
.takes(Input::PARAMS);
