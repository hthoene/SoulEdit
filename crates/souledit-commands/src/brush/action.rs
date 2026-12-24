//! What `/brush paint` and `/brush apply` do to the blocks of a shape.

use std::sync::Arc;

use souledit_core::mask::Fading;
use souledit_core::op::{Fill, Operation};
use souledit_core::pattern::{self, Pattern};
use soulkit::command::caller::Caller;
use soulkit::command::kind::Rest;
use soulkit::command::suggest::Offers;
use soulkit::command::{Fault, Kind};
use soulkit::message::Message;

use super::shape::BrushShape;
use super::surface::exposed;
use super::{Stroked, Target};
use crate::blocks::BlockPattern;
use crate::trees::{OneTree, Tree};
use crate::{Call, Failure, SoulEdit};

/// An action with what belongs to it.
#[derive(Clone, Copy, Debug)]
pub struct OneAction;

/// What is done to the blocks.
#[derive(Debug)]
pub enum Action {
    /// They are set.
    Set(Box<dyn Pattern>),
    /// Trees grow there.
    Forest(Tree),
}

/// The names of the actions.
const NAMES: [&str; 2] = ["set", "forest"];

/// The first word, what stands behind it and where that begins.
fn parted(text: &str) -> (&str, &str, usize) {
    let (name, rest) = text.split_once(' ').unwrap_or((text, ""));
    let value = rest.trim_start();
    (name, value.trim_end(), text.len() - value.len())
}

impl Kind<SoulEdit> for OneAction {
    type Value = Action;

    fn parse(&self, text: &str, caller: &dyn Caller<SoulEdit>) -> Result<Action, Fault> {
        let (name, value, start) = parted(text);
        let moved = |fault: Fault| {
            let at = |at: usize| at.saturating_add(start);
            Fault::new(at(fault.at.start)..at(fault.at.end), fault.what)
        };
        if value.is_empty() && NAMES.contains(&name) {
            return Err(Fault::end(Message::new("brush.action.missing").arg(name)));
        }
        match name {
            "set" => BlockPattern
                .parse(value, caller)
                .map(Action::Set)
                .map_err(moved),
            "forest" => OneTree
                .parse(value, caller)
                .map(Action::Forest)
                .map_err(moved),
            _ => {
                let what = Message::new("brush.action.unknown").arg(NAMES.join(", "));
                Err(Fault::new(0..name.len(), what))
            }
        }
    }

    fn fits(&self, text: &str, _: &dyn Caller<SoulEdit>) -> bool {
        text.parse::<f64>().is_err()
    }

    fn suggest(&self, caller: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
        let (name, _, start) = parted(offers.typed);
        if !offers.typed.contains(' ') {
            for name in NAMES {
                offers.add(name);
            }
            return;
        }
        match (name, &caller.own().context) {
            ("set", Some(context)) => {
                let value = offers.typed.get(start..).unwrap_or_default();
                let found = pattern::suggest(value, context);
                offers.from(start + found.from);
                found.texts.iter().for_each(|text| offers.add(text));
            }
            ("forest", _) => {
                offers.from(start);
                OneTree.suggest(caller, offers);
            }
            _ => {}
        }
    }

    fn explain(&self) -> Message {
        Message::new("brush.action.kind")
    }

    fn rest(&self) -> Rest {
        Rest::ButFlags
    }
}

/// Does it to a shape around the target: to all blocks, or with a density from 0 to 100 to so many of
/// those that touch air.
pub fn act(
    call: &Call<'_>,
    target: &Target<'_>,
    (shape, radius): (BrushShape, f64),
    density: Option<f64>,
    action: Action,
) -> Result<Stroked, Failure> {
    let region = shape.region(call, target, radius)?;
    let context = target.context;
    let operation = match action {
        Action::Set(pattern) => {
            let mask = density.map(|_| exposed(context)).transpose()?;
            let fill = Fill {
                shape: Arc::clone(&region.shape),
                mask,
                pattern,
                shared: Arc::clone(&context.shared),
            };
            let operation = Operation::Block(Box::new(fill));
            match density {
                Some(density) if density < 100.0 => operation.masked(Arc::new(Fading {
                    center: target.at,
                    // The corners of a cube are farther away than its radius.
                    radius: radius * 2.0,
                    decay: 0.0,
                    most: density / 100.0,
                    random: context.random(),
                })),
                _ => operation,
            }
        }
        Action::Forest(tree) => {
            let trees = call.host.trees();
            let shape = Arc::clone(&region.shape);
            let density = density.unwrap_or(100.0);
            Operation::placement(tree.forest(shape, density, target.at, context, trees)?)
        }
    };
    Ok((region, operation).into())
}
