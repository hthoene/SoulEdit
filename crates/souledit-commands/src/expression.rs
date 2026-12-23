//! Expressions as arguments of commands.

use souledit_core::expr::{ExprError, Expression, Variables, assigns};

use soulkit::command::kind::Rest;
use soulkit::command::{Caller, Fault, Kind, Offers};
use soulkit::message::Message;

use crate::SoulEdit;

/// An expression over some variables, which takes the rest of the line. The command gets its
/// text, which has been checked.
#[derive(Clone, Copy, Debug)]
pub struct Formula(pub Variables<'static>);

/// What a player is told about a mistake in an expression.
pub fn fault(error: ExprError) -> Fault {
    Fault::new(error.at, error.kind.text().into())
}

impl Kind<SoulEdit> for Formula {
    type Value = String;

    fn parse(&self, text: &str, _: &dyn Caller<SoulEdit>) -> Result<String, Fault> {
        Expression::parse(text, self.0).map_err(fault)?;
        Ok(text.to_owned())
    }

    fn suggest(&self, _: &dyn Caller<SoulEdit>, _: &mut Offers<'_>) {}

    fn explain(&self) -> Message {
        Message::new("common.kind.expression")
    }

    fn rest(&self) -> Rest {
        Rest::ButFlags
    }

    fn keeps_flag(&self, text: &str, letter: char) -> bool {
        assigns(text, letter.encode_utf8(&mut [0; 4]))
    }
}
