//! `/scroll`: what the mouse wheel changes while the brush is in a hand.

use soulkit::arguments;
use soulkit::command::caller::Caller;
use soulkit::command::kind::Choice;
use soulkit::command::suggest::Offers;
use soulkit::command::{Fault, Kind, Many, Required, Switch};
use soulkit::message::Message;

use super::choosing;
use super::held::change;
use crate::blocks::{BlockMask, BlockPattern, Later};
use crate::schematic::FileOrFolder;
use crate::web::OrWeb;
use crate::session::Scroll;
use crate::{Command, Hand, SoulEdit};

/// What it can change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum What {
    None,
    Size,
    Range,
    Target,
    Visual,
    Pattern,
    Mask,
    Clipboard,
}

const WHAT: Choice<What> = Choice(&[
    (&["none"], What::None),
    (&["size"], What::Size),
    (&["range"], What::Range),
    (&["target"], What::Target),
    (&["visual"], What::Visual),
    (&["pattern"], What::Pattern),
    (&["mask"], What::Mask),
    (&["clipboard"], What::Clipboard),
]);

/// One of the patterns or masks the wheel goes through, or where the schematics are.
#[derive(Debug)]
struct Step;

impl Kind<SoulEdit> for Step {
    type Value = String;

    /// Whether it is a pattern or a mask is only known with the argument before it.
    fn parse(&self, text: &str, _: &dyn Caller<SoulEdit>) -> Result<String, Fault> {
        Ok(text.to_owned())
    }

    fn suggest(&self, caller: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
        match offers.earlier("what") {
            Some("pattern") => BlockPattern.suggest(caller, offers),
            Some("mask") => BlockMask.suggest(caller, offers),
            Some("clipboard") => FileOrFolder.suggest(caller, offers),
            _ => {}
        }
    }

    fn explain(&self) -> Message {
        Message::new("brush.scroll.values")
    }
}

arguments! {
    struct Input for SoulEdit {
        what: What = Required(WHAT),
        values: Vec<String> = Many(Step),
        off_hand: bool = Switch('h'),
    }
}

pub const COMMAND: Command = Command::with(
    &["scroll"],
    "souledit.brush.options.scroll",
    |given, call| {
        let Input {
            what,
            values,
            off_hand,
        } = Input::read(given)?;
        let hand = Hand::of(off_hand);
        if what == What::Clipboard {
            let [name] = values.as_slice() else {
                return Err(Message::new("brush.scroll.no-file").into());
            };
            let name = OrWeb(FileOrFolder).parse(name, call.host);
            return choosing::begin(call, hand, name.map_err(|fault| fault.what)?);
        }
        let takes_values = matches!(what, What::Pattern | What::Mask);
        if takes_values == values.is_empty() {
            return Err(Message::new(if takes_values {
                "brush.scroll.no-values"
            } else {
                "brush.scroll.too-much"
            })
            .into());
        }
        for value in &values {
            let read = if what == What::Pattern {
                Later(BlockPattern).parse(value, call.host)
            } else {
                Later(BlockMask).parse(value, call.host)
            };
            read.map_err(|fault| fault.what)?;
        }
        let (scroll, text) = match what {
            What::None | What::Clipboard => (Scroll::None, "brush.scroll.none"),
            What::Size => (Scroll::Size, "brush.scroll.size"),
            What::Range => (Scroll::Range, "brush.scroll.range"),
            What::Target => (Scroll::Target, "brush.scroll.target"),
            What::Visual => (Scroll::Visual, "brush.scroll.visual"),
            What::Pattern => (Scroll::Pattern(values), "brush.scroll.pattern"),
            What::Mask => (Scroll::Mask(values), "brush.scroll.mask"),
        };
        change(call, hand, Message::new(text), |binding| {
            let missing = match scroll {
                Scroll::Size => ("radius", "brush.size.none"),
                Scroll::Pattern(_) => ("pattern", "brush.material.none"),
                _ => ("", ""),
            };
            let brush = super::find(&binding.brush, call.state);
            let mut params = brush.into_iter().flat_map(|brush| brush.command.params);
            if !missing.0.is_empty() && !params.any(|param| param.name == missing.0) {
                return Err(Message::new(missing.1).arg(binding.brush.clone()));
            }
            binding.scroll = scroll;
            binding.choices = None;
            Ok(())
        })
    },
)
.text("brush.scroll")
.takes(Input::PARAMS)
.player();
