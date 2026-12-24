//! `/tool info`: tells everything about a block.

use std::borrow::Cow;

use soulkit::message::{Message, Tone};

use super::{Tool, Use, binds};
use crate::Outcome;
use crate::selection::shown;

/// Lets a player see what block entities hold.
pub const DATA: &str = "souledit.nbt";

pub const TOOL: Tool = Tool::new(
    binds(
        &["info"],
        "souledit.tool.info",
        "tool.info",
        &[],
    )
    .familiar(&["info"]),
    |_, _| Ok(()),
)
.right(Use::Near(|_, call, clicked| {
    let Some(look) = call.host.look(clicked.at, call.host.may(DATA)) else {
        return Ok(Outcome::nothing());
    };
    let block = clicked.context.states.text(clicked.state).to_string();
    let mut lines = vec![
        Message::new("tool.info.block")
            .arg(Message::from(block).tone(Tone::Label))
            .arg(Message::from(shown(clicked.at)).tone(Tone::Place))
            .tone(Tone::Quiet),
        Message::new("tool.info.light").arg(light_of(look.light)).tone(Tone::Neutral),
    ];
    if let Some(above) = look.light_above {
        lines.push(Message::new("tool.info.light-above").arg(light_of(above)).tone(Tone::Neutral));
    }
    lines.push(Message::new("tool.info.biome").arg(look.biome).tone(Tone::Neutral));
    if let Some(data) = look.data {
        let data = cut(&data, call.settings.tools.info_max_length as usize).into_owned();
        lines.push(Message::new("tool.info.data").arg(data).tone(Tone::Quiet));
    }
    Ok(Outcome::Reply(lines))
}));

/// The light of the sky and that of blocks.
pub fn light_of([sky, block]: [u32; 2]) -> Message {
    Message::new("tool.info.light-of").arg(sky).arg(block)
}

/// A text with so many characters at most.
pub fn cut(text: &str, most: usize) -> Cow<'_, str> {
    match text.char_indices().nth(most) {
        Some((end, _)) => Cow::Owned(format!("{}…", &text[..end])),
        None => Cow::Borrowed(text),
    }
}
