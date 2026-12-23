//! `//pos2`: sets the second position.

use super::pos1::set;
use crate::common::args::{Optional, arguments};
use crate::common::kind::Coordinates;
use crate::session::Which;
use crate::{Command, SenderKind};
use souledit_core::common::pos::BlockPos;

arguments! {
    struct Input {
        coordinates: Option<BlockPos> = Optional(Coordinates),
    }
}

pub const COMMAND: Command = Command {
    group: None,
    names: &["/pos2"],
    familiar: &[],
    permission: "souledit.selection.pos",
    sender: SenderKind::Any,
    text: "selection.pos2",
    params: Input::PARAMS,
    run: |given, call| set(call, Which::Second, Input::read(given)?.coordinates),
};
