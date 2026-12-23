//! `//sel`: clears the selection or chooses its shape.

use souledit_core::common::shape::{Selection, SelectionKind};
use souledit_core::mask;

use crate::blocks::BlockMask;
use crate::common::args::{Optional, Switch, arguments};
use crate::common::caller::Caller;
use crate::common::fault::Fault;
use crate::common::kind::Kind;
use crate::common::message::{Click, Message, Tone};
use crate::common::suggest::Offers;
use crate::session::Selections;
use crate::{Command, Outcome, SenderKind};

arguments! {
    struct Input {
        shape: Option<Chosen> = Optional(OneShape),
        default: bool = Switch('d'),
    }
}

pub const COMMAND: Command = Command {
    group: None,
    names: &["/sel", ";", "/desel", "/deselect"],
    familiar: &[],
    permission: "souledit.selection.sel",
    sender: SenderKind::Any,
    text: "selection.sel",
    params: Input::PARAMS,
    run: |given, call| {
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
            Some(_) => Message::new("selection.sel.shape").arg(line(kind)),
            None => Message::new("selection.sel.cleared"),
        }];
        if input.default {
            lines.push(Message::new("selection.sel.default").arg(kind.name()));
        }
        Ok(Outcome::Reply(lines))
    },
};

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

impl Kind for OneShape {
    type Value = Chosen;

    fn parse(&self, text: &str, caller: &dyn Caller) -> Result<Chosen, Fault> {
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
                    [Message::text("\n"), line(kind).click(click)]
                });
                let first = Message::new("selection.sel.unknown");
                Fault::all(text, Message::join([first].into_iter().chain(lines)))
            })
    }

    fn suggest(&self, caller: &dyn Caller, offers: &mut Offers<'_>) {
        if let Some(typed) = offers.typed.strip_prefix(FUZZY)
            && let Some(context) = caller.context()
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

/// A kind in one line: its name and what the clicks do.
fn line(kind: SelectionKind) -> Message {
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
    .arg(Message::text(kind.name()).tone(Tone::Accent))
}
