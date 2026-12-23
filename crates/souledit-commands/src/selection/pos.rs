//! `//pos`: sets several points at once.

use souledit_core::common::pos::BlockPos;
use souledit_core::common::shape::SelectionKind;

use super::change::{point, set, with_volume};
use super::sel::OneShape;
use crate::common::args::{Many, Setting, arguments};
use crate::common::kind::Coordinates;
use crate::session::Which;
use crate::{Command, SenderKind};

arguments! {
    struct Input {
        points: Vec<BlockPos> = Many(Coordinates),
        shape: Option<SelectionKind> = Setting('s', OneShape),
    }
}

pub const COMMAND: Command = Command {
    group: None,
    names: &["/pos"],
    familiar: &[],
    permission: "souledit.selection.pos",
    sender: SenderKind::Any,
    text: "selection.pos",
    params: Input::PARAMS,
    run: |given, call| {
        let input = Input::read(given)?;
        let first = point(call, input.points.first().copied())?;
        let world = call.world()?;
        if let Some(kind) = input.shape {
            call.session.change(|session| {
                let selection = session.selections.of(&world);
                *selection = selection.converted(kind);
            });
        }
        let (line, mut selection) = set(call, Which::First, first)?;
        let mut lines = vec![line];
        for &at in input.points.iter().skip(1) {
            let (line, now) = set(call, Which::Second, at)?;
            lines.push(line);
            selection = now;
        }
        Ok(with_volume(lines, &selection))
    },
};
