//! `//sel`: clears the selection or chooses its shape.

use souledit_core::common::shape::{Selection, SelectionKind};
use souledit_core::mask;
use soulkit::arguments;
use soulkit::command::{Caller, Fault, Kind, Offers, Optional, Switch};
use soulkit::message::{Click, Message, Tone};

use crate::blocks::BlockMask;
use crate::session::Selections;
use crate::{Command, Outcome, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        shape: Option<Chosen> = Optional(OneShape),
        default: bool = Switch('d'),
    }
}

pub const COMMAND: Command = Command::with(&["/sel", ";", "/desel", "/deselect"], "souledit.selection.sel", |given, call| {
        let input = Input::read(given)?;
        let world = call.world()?;
        let kind = call.session.change(|session| {
            if let Some(chosen) = &input.shape {
                chosen.choose(&mut session.selections, &world);
            } else {
                let selection = session.selections.of(&world);
                *selection = Selection::new(selection.kind());
            }
            let kind = session.selections.of(&world).kind();
            if input.default {
                session.selections.set_default(kind);
            }
            kind
        });
        let mut lines = vec![match input.shape {
            Some(_) => Message::new("selection.sel.shape").arg(line(kind, Tone::Plain)),
            None => Message::new("selection.sel.cleared"),
        }];
        if input.default {
            lines.push(Message::new("selection.sel.default").arg(kind.name()));
        }
        Ok(Outcome::Reply(lines))
    })
.text("selection.sel")
.takes(Input::PARAMS);

/// A kind of selections by its name; `fuzzy` may carry a mask.
#[derive(Clone, Copy, Debug)]
pub struct OneShape;

/// What stands in front of the mask.
const FUZZY: &str = "fuzzy=";

/// A kind of selections.
#[derive(Clone, Debug)]
pub struct Chosen {
    kind: SelectionKind,
    /// The mask of a fuzzy one as typed.
    mask: Option<String>,
}

impl Chosen {
    /// Gives the selection of a world this kind.
    pub fn choose(&self, selections: &mut Selections, world: &str) {
        if self.kind == SelectionKind::Fuzzy {
            selections.fuzzy_mask.clone_from(&self.mask);
        }
        let selection = selections.of(world);
        *selection = selection.converted(self.kind);
    }
}

impl Kind<SoulEdit> for OneShape {
    type Value = Chosen;

    fn parse(&self, text: &str, caller: &dyn Caller<SoulEdit>) -> Result<Chosen, Fault> {
        if let Some((name, mask)) = text.split_at_checked(FUZZY.len())
            && name.eq_ignore_ascii_case(FUZZY)
        {
            BlockMask.parse(mask, caller).map_err(|fault| {
                let place = |at: usize| at.saturating_add(FUZZY.len());
                Fault::new(place(fault.at.start)..place(fault.at.end), fault.what)
            })?;
            return Ok(Chosen {
                kind: SelectionKind::Fuzzy,
                mask: Some(mask.to_owned()),
            });
        }
        SelectionKind::parse(&text.to_ascii_lowercase())
            .map(|kind| Chosen { kind, mask: None })
            .ok_or_else(|| {
                let lines = SelectionKind::ALL.iter().flat_map(|&kind| {
                    let click = Click::Run(format!("//sel {}", kind.name()));
                    let explained = Message::new("selection.sel.choose").arg(kind.name());
                    let line = line(kind, Tone::Accent).tone(Tone::Neutral);
                    [Message::text("\n"), line.click(click).hover(explained)]
                });
                let first = Message::new("selection.sel.unknown");
                Fault::all(text, Message::join([first].into_iter().chain(lines)))
            })
    }

    fn suggest(&self, caller: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
        if let Some(typed) = offers.typed.strip_prefix(FUZZY)
            && let Some(context) = caller.own().context.as_ref()
        {
            let found = mask::suggest(typed, context);
            offers.from(FUZZY.len() + found.from);
            for text in &found.texts {
                offers.add(text);
            }
            return;
        }
        for kind in SelectionKind::ALL {
            offers.add(kind.name());
        }
    }

    fn explain(&self) -> Message {
        let names: Vec<_> = SelectionKind::ALL.iter().map(|kind| kind.name()).collect();
        Message::new("common.kind.choice").arg(names.join(", "))
    }
}

/// A kind in one line: its name, in a list with a tone of its own, and what the clicks do.
fn line(kind: SelectionKind, name: Tone) -> Message {
    Message::new(match kind {
        SelectionKind::Cuboid => "selection.shape.cuboid",
        SelectionKind::Extend => "selection.shape.extend",
        SelectionKind::Polygon => "selection.shape.poly",
        SelectionKind::Ellipsoid => "selection.shape.ellipsoid",
        SelectionKind::Sphere => "selection.shape.sphere",
        SelectionKind::Cylinder => "selection.shape.cyl",
        SelectionKind::Convex => "selection.shape.convex",
        SelectionKind::Fuzzy => "selection.shape.fuzzy",
    })
    .arg(Message::text(kind.name()).tone(name))
}
