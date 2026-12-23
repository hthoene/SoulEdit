//! `//hpos1`: sets the first point to the block the player looks at.

use soulkit::message::Message;

use super::change::click;
use crate::session::Which;
use crate::{Command, };

pub const COMMAND: Command = Command::with(&["/hpos1"], "souledit.selection.hpos", |_, call| {
        let range = call.settings.trace.max_range;
        let at = call.host.target(range);
        let at = at.ok_or_else(|| Message::new("common.no-target").arg(range))?;
        click(call, Which::First, at)
    })
.text("selection.hpos1")
.player();
