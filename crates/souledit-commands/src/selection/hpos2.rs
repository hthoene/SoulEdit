//! `//hpos2`: sets the second point to the block the player looks at.

use super::change::click;
use crate::common::message::Message;
use crate::session::Which;
use crate::{Command, SenderKind};

pub const COMMAND: Command = Command {
    group: None,
    names: &["/hpos2"],
    familiar: &[],
    permission: "souledit.selection.hpos",
    sender: SenderKind::Player,
    text: "selection.hpos2",
    params: &[],
    run: |_, call| {
        let range = call.settings.trace_range;
        let at = call.host.target(range);
        let at = at.ok_or_else(|| Message::new("common.no-target").arg(range))?;
        click(call, Which::Second, at)
    },
};
