//! `/tool navwand`: another item to move with.

use super::{Tool, Use, binds};
use crate::navigation;

pub const TOOL: Tool = Tool::new(
    binds(
        &["navwand"],
        "souledit.tool.navwand",
        "tool.navwand",
        &[],
    )
    .familiar(&["navwand"]),
    |_, _| Ok(()),
)
.right(Use::Own(|call| {
    navigation::click(call, false, call.settings.wand.navigation_range)
}))
.left(Use::Own(|call| {
    navigation::click(call, true, call.settings.wand.navigation_range)
}));
