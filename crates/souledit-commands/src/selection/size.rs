//! `//size`: tells how large the selection is.

use super::change::shown;
use crate::common::message::Message;
use crate::edit::grouped;
use crate::session::explain_selection;
use crate::{Command, Outcome, SenderKind};

/// Points told at most; an unlimited selection may have any number.
const MAX_POINTS: usize = 20;

pub const COMMAND: Command = Command {
    group: None,
    names: &["/size"],
    familiar: &[],
    permission: "souledit.selection.size",
    sender: SenderKind::Any,
    text: "selection.size",
    params: &[],
    run: |_, call| {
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
            let size = region.bounds().size();
            let line = Message::new("selection.size.size");
            lines.push(size.into_iter().fold(line, Message::arg));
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
