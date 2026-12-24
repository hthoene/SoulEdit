//! `/tool none`: the item in the hand works as usual again.

use soulkit::message::Message;

use crate::brush::held;
use crate::{Command, Hand, Outcome};

pub const COMMAND: Command = Command::with(&["none", "unbind"], "souledit.tool.none", |_, call| {
    let item = held::item(call, Hand::Main)?;
    let wands = &call.settings.wand;
    let done = call.session.change(|session| {
        if session.bindings.remove(&item).is_some() {
            return Some("tool.none.done");
        }
        let off = if item == wands.item {
            &mut session.selections.wand_off
        } else if item == wands.navigation_item {
            &mut session.navigation_off
        } else {
            return None;
        };
        let was_on = !*off;
        *off = true;
        was_on.then_some(if item == wands.item {
            "tool.none.wand"
        } else {
            "tool.none.navigation"
        })
    });
    Ok(Outcome::reply(match done {
        Some("tool.none.done") => Message::new("tool.none.done").arg(item),
        Some(done) => Message::new(done),
        None => Message::new("tool.none.nothing"),
    }))
})
.within(&super::GROUP)
.text("tool.none")
.player()
// Everybody may let go of a tool, also one they may no longer use.
.asks_itself()
.familiar(&["none"]);
