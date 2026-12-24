//! `/brush layer`: replaces the surface around the target by layers.

use std::sync::Arc;

use souledit_core::common::state::Fact;
use souledit_core::op::{Layers, Operation};
use souledit_core::pattern::Pattern;
use soulkit::arguments;
use soulkit::command::kind::SIZE;
use soulkit::command::{Caller, Fault, Kind, Offers, Required};
use soulkit::message::Message;

use super::shape::BrushShape;
use super::{Brush, binds};
use crate::SoulEdit;
use crate::blocks::BlockPattern;

/// The most layers. Each one reads the blocks one farther around the brush.
const MOST: usize = 64;

/// Patterns, one for each layer: `grass_block,dirt,dirt,stone`.
#[derive(Clone, Copy, Debug)]
struct Stack;

arguments! {
    struct Input for SoulEdit {
        radius: f64 = Required(SIZE),
        pattern: Vec<Box<dyn Pattern>> = Required(Stack),
    }
}

/// The parts of a text between its commas, those inside of brackets left out, and where they begin.
fn parts(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut depth = 0_u32;
    let mut start = 0;
    let part = text.split(move |c| {
        match c {
            '[' | '{' | '(' => depth += 1,
            ']' | '}' | ')' => depth = depth.saturating_sub(1),
            _ => {}
        }
        c == ',' && depth == 0
    });
    part.map(move |part| {
        let from = start;
        start += part.len() + 1;
        (from, part)
    })
}

impl Kind<SoulEdit> for Stack {
    type Value = Vec<Box<dyn Pattern>>;

    fn parse(&self, text: &str, caller: &dyn Caller<SoulEdit>) -> Result<Self::Value, Fault> {
        if parts(text).count() > MOST {
            return Err(Fault::all(text, Message::new("brush.layer.too-many").arg(MOST)));
        }
        let layers = parts(text).map(|(start, part)| {
            BlockPattern.parse(part, caller).map_err(|fault| {
                let at = start + fault.at.start..start + fault.at.end;
                Fault::new(at, fault.what)
            })
        });
        layers.collect()
    }

    fn suggest(&self, caller: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
        // A pattern is a list with commas as well.
        BlockPattern.suggest(caller, offers);
    }

    fn explain(&self) -> Message {
        Message::new("brush.layer.kind")
    }
}

pub const BRUSH: Brush = Brush::new(
    binds(&["layer"], "souledit.brush.layer", "brush.layer", Input::PARAMS),
    |given, call, target| {
        let input = Input::read(given)?;
        let region = BrushShape::Sphere.region(call, target, input.radius)?;
        let layers = Layers {
            shape: Arc::clone(&region.shape),
            air: target.context.states.with_fact(Fact::Air).clone(),
            patterns: input.pattern,
            shared: Arc::clone(&target.context.shared),
        };
        Ok((region, Operation::whole(layers)).into())
    },
);

#[cfg(test)]
mod tests {
    use super::parts;

    #[test]
    fn commas_in_brackets_belong_to_a_layer() {
        let found: Vec<_> = parts("a[x=1,y=2],b,,{c,(d,e)}").collect();
        assert_eq!(found, [(0, "a[x=1,y=2]"), (11, "b"), (13, ""), (14, "{c,(d,e)}")]);
    }
}
