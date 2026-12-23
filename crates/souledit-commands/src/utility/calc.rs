//! `//calc`: the value of an expression.

use std::hash::{BuildHasher, RandomState};

use souledit_core::common::pos::BlockPos;
use souledit_core::common::random::PositionRandom;
use souledit_core::expr::{ExprError, Expression, Memory, Place, Variables};

use crate::common::args::{Required, arguments};
use crate::common::message::{Click, Message, Tone};
use crate::expression::{Formula, fault};
use crate::{Command, Outcome, SenderKind};

/// Nothing is known from outside.
const NOTHING: Variables<'static> = Variables {
    names: &[],
    world: false,
};

arguments! {
    struct Input {
        expression: String = Required(Formula(NOTHING)),
    }
}

pub const COMMAND: Command = Command {
    group: None,
    names: &["/calc", "/calculate", "/eval", "/evaluate", "/solve"],
    familiar: &[],
    permission: "souledit.utility.calc",
    sender: SenderKind::Any,
    text: "utility.calc",
    params: Input::PARAMS,
    run: |given, call| {
        let text = Input::read(given)?.expression;
        let typed = call.command.typed();
        Ok(Outcome::Later(Box::new(move |_| match value(&text) {
            Ok(value) => {
                let value = shown(value);
                let click = Click::Copy(value.clone());
                let value = Message::text(value).tone(Tone::Accent).click(click);
                vec![Message::new("utility.calc.result").arg(text).arg(value)]
            }
            Err(error) => {
                let fault = fault(error);
                vec![fault.what.clone().tone(Tone::Error), fault.mark(&typed, &text)]
            }
        })))
    },
};

fn value(text: &str) -> Result<f64, ExprError> {
    let expression = Expression::parse(text, NOTHING)?;
    let mut place = Place {
        at: BlockPos::new(0, 0, 0),
        // Another one for each command.
        random: PositionRandom::new(RandomState::new().hash_one(0)),
        world: None,
        shared: &mut Memory::new(),
    };
    expression.run(&mut expression.frame(), &[], &mut place)
}

/// A number with at most 12 digits that count, whole ones with all; very large and small ones
/// with an exponent.
fn shown(value: f64) -> String {
    if value == 0.0 {
        return "0".to_owned();
    }
    if value.fract() == 0.0 && value.abs() < 1e15 {
        return value.to_string();
    }
    let rounded = format!("{value:.11e}").parse().unwrap_or(value);
    if !rounded.is_finite() || (1e-6..1e15).contains(&rounded.abs()) {
        return rounded.to_string();
    }
    format!("{rounded:e}")
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use crate::session::Sender;
    use crate::testing::Server;

    #[test]
    fn shows_the_value_with_twelve_digits() {
        let mut server = Server::new("calc");
        for (line, answer) in [
            ("//calc 0.1+0.2", "0.1+0.2 = 0.3"),
            ("//calc 1 + 2 * 3", "1 + 2 * 3 = 7"),
            ("//calculate a=5; a^2", "a=5; a^2 = 25"),
            ("//eval pi", "pi = 3.14159265359"),
            ("//evaluate -(2^2)", "-(2^2) = -4"),
            ("//solve 10^20", "10^20 = 1e20"),
            ("//calc 2^40", "2^40 = 1099511627776"),
            ("//calc 1/3000000000", "1/3000000000 = 3.33333333333e-10"),
            ("//calc 0*(0-1)", "0*(0-1) = 0"),
            ("//calc 1/0", "1/0 = inf"),
            ("//calc 0/0", "0/0 = NaN"),
            ("//calc -- -e", "-e = -2.71828182846"),
        ] {
            assert_eq!(server.type_line(line), [answer]);
        }
        server.sender = Sender::Console;
        let slot = server.state.sessions.join(server.sender);
        server.state.load_session(&slot, SystemTime::now()).unwrap();
        assert_eq!(server.type_line("//calc 4!"), ["4! = 24"]);
    }

    #[test]
    fn mistakes_are_marked() {
        let server = Server::new("calc-mistakes");
        assert_eq!(
            server.type_line("//calc 1 + b * 2"),
            [
                "Nothing is known about b. Give it a value first, such as a=5.",
                "//calc 1 + b ← here * 2",
                "Usage: //calc <expression>"
            ]
        );
        assert_eq!(
            server.type_line("//calc query(0,0,0,1,0)")[0],
            "There are no blocks to ask for here."
        );
        assert_eq!(
            server.type_line("//calc 1; while(1) 2"),
            ["A loop can repeat at most 256 times.", "//calc 1; while(1) ← here 2"]
        );
    }
}
