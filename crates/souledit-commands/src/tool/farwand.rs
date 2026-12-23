//! `/tool farwand`: selects blocks far away.

use super::{Tool, Use, binds};
use crate::selection;
use crate::session::Which;

pub const TOOL: Tool = Tool::new(
    binds(
        &["farwand"],
        "souledit.tool.farwand",
        "tool.farwand",
        &[],
    )
    .familiar(&["farwand"]),
    |_, _| Ok(()),
)
.right(Use::Far(|_, call, clicked| {
    selection::click(call, Which::Second, clicked.at)
}))
.left(Use::Far(|_, call, clicked| {
    selection::click(call, Which::First, clicked.at)
}));
