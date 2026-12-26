//! `//history`: lists the edits that can be undone.

use std::time::Duration;

use soulkit::arguments;
use soulkit::command::caller::OnlinePlayer;
use soulkit::command::kind::{OnePlayer, PAGE};
use soulkit::command::page::page;
use soulkit::command::{Optional, Setting};
use soulkit::message::{Click, Message, Tone};

use super::now_ms;
use super::steps::unusable;
use crate::edit::{file_size, grouped};
use crate::{Command, Outcome, SoulEdit};

/// The permission to see the edits of others.
const OTHERS: &str = "souledit.history.list.others";

arguments! {
    struct Input for SoulEdit {
        page: Option<usize> = Setting('p', PAGE),
        player: Option<OnlinePlayer> = Optional(OnePlayer),
    }
}

pub const COMMAND: Command = Command::with(&["/history"], "souledit.history.list", |given, call| {
        let input = Input::read(given)?;
        let of = input.player.as_ref().map_or_else(String::new, |player| format!(" {}", player.name));
        let whose = call.whose(input.player, OTHERS)?;
        let (state, command) = (call.state.clone(), call.command.typed());
        Ok(Outcome::Later(Box::new(move |_| {
            let history = match state.sessions.history(&state.sessions.get(whose)) {
                Ok(history) => history,
                Err(error) => return vec![unusable(&error).tone(Tone::Error)],
            };
            let entries = history.entries().into_iter().rev();
            let entries = entries.filter(|entry| !entry.is_undone && !entry.is_damaged);
            let edits: Vec<_> = (1_usize..).zip(entries).collect();
            if edits.is_empty() {
                return vec![Message::new("history.undo.nothing")];
            }
            let now = now_ms();
            let title = Message::new("history.edits.title").arg(edits.len());
            page(title, &edits, input.page, &format!("{command}{of}"), |(number, entry)| {
                // Of a file that cannot be read the list still knows the rest.
                let typed = history.info(entry.number).map_or_else(|_| "?".to_owned(), |info| info.command);
                Message::new("history.edits.line")
                    .arg(*number)
                    .arg(Message::text(typed).tone(Tone::Accent))
                    .arg(Message::ago(Duration::from_millis(now.saturating_sub(entry.time_ms))))
                    .arg(grouped(entry.changed))
                    .arg(file_size(entry.bytes))
                    .click(Click::Suggest(format!("//undo {number}{of}")))
            })
            .unwrap_or_else(|fault| vec![fault.what.tone(Tone::Error)])
        })))
    })
.text("history.edits")
.takes(Input::PARAMS);
