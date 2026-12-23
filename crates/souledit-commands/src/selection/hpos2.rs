//! `//hpos2`: sets the second point to the block the player looks at.

use soulkit::message::Message;

use super::change::click;
use crate::session::Which;
use crate::{Command, };

pub const COMMAND: Command = Command::with(&["/hpos2"], "souledit.selection.hpos", |_, call| {
        let range = call.settings.trace.max_range;
        let at = call.host.target(range);
        let at = at.ok_or_else(|| Message::new("common.no-target").arg(range))?;
        click(call, Which::Second, at)
    })
.text("selection.hpos2")
.player();
