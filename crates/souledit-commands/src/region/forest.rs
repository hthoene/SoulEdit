//! `//forest`: lets trees grow in the region.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use souledit_core::engine::End;
use souledit_core::op::Operation;
use soulkit::arguments;
use soulkit::command::Or;
use soulkit::command::kind::Decimal;
use soulkit::message::Message;

use crate::edit::{finished, grouped};
use crate::trees::{OneTree, Tree};
use crate::{Command, Outcome, SoulEdit, Tell};

arguments! {
    struct Input for SoulEdit {
        tree: Tree = Or(OneTree, "oak"),
        density: f64 = Or(Decimal(0.0, 100.0), "5"),
    }
}

pub const COMMAND: Command = Command::with(&["/forest"], "souledit.region.forest", |given, call| {
    let mut region = call.region()?;
    let input = Input::read(given)?;
    let forest = input.tree.forest(
        Arc::clone(&region.shape),
        input.density,
        region.shape.bounds().min(),
        call.context()?,
        call.host.trees(),
    )?;
    let grown = Arc::clone(&forest.grown);
    let operation = Operation::placement(forest);
    region.shape = Arc::new(operation.bounds());
    call.may_wait(call.sender)?;
    let mut edit = call.new_edit(region, operation);
    let (outside, is_recorded) = (edit.outside, edit.recording.is_some());
    edit.tell = Some(Tell::new(move |summary| {
        let mut lines = finished(summary, outside, is_recorded);
        // An edit that ended early may have planned more trees than it has set.
        if summary.end == End::Done {
            let count = grouped(grown.load(Ordering::Relaxed));
            lines.push(Message::new("region.forest.grown").arg(count));
        }
        lines
    }));
    Ok(Outcome::Edit(edit))
})
.text("region.forest")
.takes(Input::PARAMS);
