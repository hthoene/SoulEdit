//! `//nbtinfo`: the data of the block one looks at, to read and to copy.

use soulkit::message::{Click, Message, Tone};

use super::info::{DATA, cut};
use crate::selection::shown;
use crate::{Command, Outcome};

/// A click copies no more bytes: the client takes no longer text in a message.
const MOST_COPIED: usize = 32_000;

pub const COMMAND: Command = Command::with(&["/nbtinfo"], "souledit.tool.info", |_, call| {
        if !call.host.may(DATA) {
            return Err(Message::new("tool.nbtinfo.not-allowed").arg(DATA).into());
        }
        let range = call.settings.trace.max_range;
        let at = call.host.target(range);
        let at = at.ok_or_else(|| Message::new("common.no-target").arg(range))?;
        let (Some(state), Some(look)) = (call.host.state(at), call.host.look(at, true)) else {
            return Err(Message::new("common.no-target").arg(range).into());
        };
        let block = call.context()?.states.text(state).to_string();
        let about = |key| {
            Message::new(key)
                .arg(Message::from(block).tone(Tone::Label))
                .arg(Message::from(shown(at)).tone(Tone::Place))
                .tone(Tone::Quiet)
        };
        let Some(data) = look.data else {
            return Ok(Outcome::reply(about("tool.nbtinfo.none")));
        };
        let most = call.settings.tools.info_max_length as usize;
        let mut text = Message::join(colored(&cut(&data, most)));
        if data.len() <= MOST_COPIED {
            text = text
                .click(Click::Copy(data))
                .hover(Message::new("tool.nbtinfo.copy"));
        }
        Ok(Outcome::Reply(vec![about("tool.info.block"), text]))
    })
.text("tool.nbtinfo")
.player();

/// Data as text in the colours of names, values and what stands between them.
fn colored(text: &str) -> Vec<Message> {
    let mut parts = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let end = piece(rest);
        let (part, after) = rest.split_at(end);
        let tone = if part.starts_with(is_between) {
            Tone::Quiet
        } else if after.trim_start().starts_with(':') {
            Tone::Label
        } else {
            Tone::Value
        };
        parts.push(Message::text(part).tone(tone));
        rest = after;
    }
    parts
}

fn is_between(c: char) -> bool {
    "{}[],:;".contains(c) || c.is_whitespace()
}

/// Where the first piece of a text ends that is not empty.
fn piece(text: &str) -> usize {
    let mut chars = text.char_indices();
    let first = chars.next().map_or(' ', |(_, c)| c);
    let is_over = |c: char| is_between(c) != is_between(first);
    if !matches!(first, '"' | '\'') {
        return text.find(is_over).unwrap_or(text.len());
    }
    let mut is_escaped = false;
    for (at, c) in chars {
        if c == first && !is_escaped {
            return at + c.len_utf8();
        }
        is_escaped = c == '\\' && !is_escaped;
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use soulkit::message::{Content, Tone};

    use super::{colored, cut};
    use crate::testing::Server;

    #[test]
    fn data_is_shown_only_with_its_permission() {
        let server = Server::new("nbtinfo");
        let block = "minecraft:air at 20, 70, 5";
        assert_eq!(server.type_line("//nbtinfo"), [block, "{Items:[]}"]);
        server.configure("tools.info-max-length = 6");
        let mut server = server.again();
        assert_eq!(server.type_line("//nbtinfo"), [block, "{Items…"]);
        server.denied.push("souledit.nbt");
        let lines = server.type_line("//nbtinfo");
        assert_eq!(lines, ["The data of blocks is only shown with the permission souledit.nbt."]);
        server.denied.clear();
        server.configure("trace.max-range = 200");
        let server = server.again();
        assert_eq!(server.type_line("//nbtinfo").len(), 1);
    }

    #[test]
    fn names_and_values_have_their_colours() {
        let text = r#"{a:1b, "b c": "x\":}",l:[I;-1,2],s:'é{'}"#;
        let parts = colored(text);
        let read = |tone| -> Vec<&str> {
            let of_tone = parts.iter().filter(|part| part.tone == tone);
            let text = of_tone.map(|part| match &part.content {
                Content::Text(text) => text.as_str(),
                other => panic!("{other:?}"),
            });
            text.collect()
        };
        assert_eq!(read(Tone::Label), ["a", "\"b c\"", "l", "s"]);
        assert_eq!(read(Tone::Value), ["1b", r#""x\":}""#, "I", "-1", "2", "'é{'"]);
        assert_eq!(colored("{a:\"cut…").len(), 4);
        assert_eq!(cut("ü\n§cb", 4), "ü\\u000a\\u00a7c…");
    }
}
