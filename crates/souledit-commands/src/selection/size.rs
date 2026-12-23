//! `//size`: tells how large the selection or the clipboard is.

use souledit_core::common::pos::BlockPos;

use super::change::shown;
use crate::clipboard::held;
use crate::common::args::{Switch, arguments};
use crate::common::message::Message;
use crate::edit::grouped;
use crate::session::explain_selection;
use crate::{Answer, Call, Command, Outcome, SenderKind};

/// Points told at most; an unlimited selection may have any number.
const MAX_POINTS: usize = 20;

arguments! {
    struct Input {
        clipboard: bool = Switch('c'),
    }
}

pub const COMMAND: Command = Command {
    group: None,
    names: &["/size"],
    familiar: &[],
    permission: "souledit.selection.size",
    sender: SenderKind::Any,
    text: "selection.size",
    params: Input::PARAMS,
    run: |given, call| {
        if Input::read(given)?.clipboard {
            return clipboard(call);
        }
        let world = call.world()?;
        let selection = call
            .session
            .with(|session| session.selections.get(&world).cloned())
            .ok_or_else(|| Message::new("common.selection.none"))?;
        let region = selection.region().map_err(explain_selection)?;
        // Counting a round shape can take a while.
        Ok(Outcome::Later(Box::new(move |_| {
            let points = selection.points();
            let mut lines = vec![Message::new("selection.size.shape").arg(selection.kind().name())];
            for (index, &at) in points.iter().enumerate().take(MAX_POINTS) {
                let line = Message::new("selection.size.point").arg(index + 1);
                lines.push(line.arg(shown(at)));
            }
            lines.push(size(region.bounds().size()));
            if let [a, b, ..] = points[..] {
                let square = [(a.x, b.x), (a.y, b.y), (a.z, b.z)]
                    .map(|(a, b)| (f64::from(a) - f64::from(b)).powi(2));
                let distance = square.iter().sum::<f64>().sqrt();
                let line = Message::new("selection.size.distance");
                lines.push(line.arg(format!("{distance:.1}")));
            }
            lines.push(Message::new("selection.size.blocks").arg(grouped(region.volume())));
            lines
        })))
    },
};

fn size(size: [u32; 3]) -> Message {
    size.into_iter()
        .fold(Message::new("selection.size.size"), Message::arg)
}

/// Describes the clipboard as it would be pasted now.
fn clipboard(call: &Call<'_>) -> Answer {
    let held = held(call)?;
    let bounds = held.bounds_at(BlockPos::new(0, 0, 0));
    let [x, y, z] = [bounds.min().x, bounds.min().y, bounds.min().z];
    let mut lines = vec![
        size(bounds.size()),
        Message::new("selection.size.origin").arg(shown(BlockPos::new(-x, -y, -z))),
    ];
    match held.clipboard.content() {
        Ok(content) => lines.extend([
            Message::new("selection.size.blocks").arg(grouped(content.blocks())),
            Message::new("selection.size.block-entities").arg(grouped(content.block_entities())),
        ]),
        Err(_) => lines.push(Message::new("selection.size.pending")),
    }
    Ok(Outcome::Reply(lines))
}
