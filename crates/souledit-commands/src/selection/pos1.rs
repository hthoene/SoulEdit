//! `//pos1`: sets the first point.

use souledit_core::common::pos::BlockPos;

use super::change::{click, point};
use crate::common::args::{Optional, arguments};
use crate::common::kind::Coordinates;
use crate::session::Which;
use crate::{Command, SenderKind};

arguments! {
    struct Input {
        coordinates: Option<BlockPos> = Optional(Coordinates),
    }
}

pub const COMMAND: Command = Command {
    group: None,
    names: &["/pos1"],
    familiar: &[],
    permission: "souledit.selection.pos",
    sender: SenderKind::Any,
    text: "selection.pos1",
    params: Input::PARAMS,
    run: |given, call| {
        let at = point(call, Input::read(given)?.coordinates)?;
        click(call, Which::First, at)
    },
};
