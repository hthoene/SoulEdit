//! `//pos2`: sets the second point.

use souledit_core::common::pos::BlockPos;
use soulkit::arguments;
use soulkit::command::Optional;
use soulkit::command::kind::Coordinates;

use super::change::{click, point};
use crate::session::Which;
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        coordinates: Option<BlockPos> = Optional(Coordinates),
    }
}

pub const COMMAND: Command = Command::with(&["/pos2"], "souledit.selection.pos", |given, call| {
        let at = point(call, Input::read(given)?.coordinates)?;
        click(call, Which::Second, at)
    })
.text("selection.pos2")
.takes(Input::PARAMS);
