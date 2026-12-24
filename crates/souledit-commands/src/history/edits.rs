//! `//history`: lists the edits that can be undone.

use std::time::SystemTime;

use soulkit::arguments;
use soulkit::command::caller::OnlinePlayer;
use soulkit::command::kind::{OnePlayer, PAGE};
use soulkit::command::page::page;
use soulkit::command::{Optional, Setting};
use soulkit::message::{Click, Message, Tone};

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
            let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
            let now = now.map_or(0, |now| u64::try_from(now.as_millis()).unwrap_or(u64::MAX));
            let title = Message::new("history.edits.title").arg(edits.len());
            page(title, &edits, input.page, &format!("{command}{of}"), |(number, entry)| {
                // Of a file that cannot be read the list still knows the rest.
                let typed = history.info(entry.number).map_or_else(|_| "?".to_owned(), |info| info.command);
                Message::new("history.edits.line")
                    .arg(Message::from(*number).tone(Tone::Value))
                    .arg(Message::text(typed).tone(Tone::Accent))
                    .arg(age(now.saturating_sub(entry.time_ms)))
                    .arg(grouped(entry.changed))
                    .arg(file_size(entry.bytes))
                    .click(Click::Suggest(format!("//undo {number}{of}")))
            })
            .unwrap_or_else(|fault| vec![fault.what.tone(Tone::Error)])
        })))
    })
.text("history.edits")
.takes(Input::PARAMS);

/// How long ago something was, in the largest unit that fits.
pub fn age(ms: u64) -> Message {
    let seconds = ms / 1_000;
    let (text, unit) = match seconds {
        0..60 => ("history.edits.seconds", 1),
        60..3_600 => ("history.edits.minutes", 60),
        3_600..86_400 => ("history.edits.hours", 3_600),
        _ => ("history.edits.days", 86_400),
    };
    Message::new(text).arg((seconds / unit).to_string())
}

#[cfg(test)]
mod tests {
    use crate::testing::english;

    use super::*;

    #[test]
    fn ages_use_the_largest_unit() {
        let ages = [999, 59_999, 60_000, 7_200_000, 200_000_000].map(|ms| english(&age(ms)));
        assert_eq!(ages, ["0 s ago", "59 s ago", "1 min ago", "2 h ago", "2 d ago"]);
    }
}
