//! `/tool info`: tells everything about a block.

use soulkit::message::Message;

use super::{Tool, Use, binds};
use crate::Outcome;
use crate::selection::shown;

/// Lets a player see what block entities hold.
const DATA: &str = "souledit.nbt";
/// So much of that is shown, in characters.
const MOST: usize = 1_000;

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
    let light = |[sky, block]: [u32; 2]| Message::new("tool.info.light-of").arg(sky).arg(block);
    let mut lines = vec![
        Message::new("tool.info.block")
            .arg(block)
            .arg(shown(clicked.at)),
        Message::new("tool.info.light").arg(light(look.light)),
    ];
    if let Some(above) = look.light_above {
        lines.push(Message::new("tool.info.light-above").arg(light(above)));
    }
    lines.push(Message::new("tool.info.biome").arg(look.biome));
    if let Some(mut data) = look.data {
        if let Some((end, _)) = data.char_indices().nth(MOST) {
            data.truncate(end);
            data.push('…');
        }
        lines.push(Message::new("tool.info.data").arg(data));
    }
    Ok(Outcome::Reply(lines))
}));
