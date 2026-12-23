//! `/tool selwand`: another item that selects like the wand.

use super::{Tool, Use, binds};
use crate::selection;
use crate::session::Which;

pub const TOOL: Tool = Tool::new(
    binds(
        &["selwand"],
        "souledit.tool.selwand",
        "tool.selwand",
        &[],
    )
    .familiar(&["selwand"]),
    |_, _| Ok(()),
)
.right(Use::Near(|_, call, clicked| {
    selection::click(call, Which::Second, clicked.at)
}))
.left(Use::Near(|_, call, clicked| {
    selection::click(call, Which::First, clicked.at)
}));
