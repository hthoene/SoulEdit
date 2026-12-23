//! `//sel`: clears the selection or chooses its shape.

use souledit_core::common::shape::{Selection, SelectionKind};

use crate::common::args::{Optional, Switch, arguments};
use crate::common::caller::Caller;
use crate::common::fault::Fault;
use crate::common::kind::Kind;
use crate::common::message::{Click, Message, Tone};
use crate::common::suggest::Offers;
use crate::{Command, Outcome, SenderKind};

arguments! {
    struct Input {
        shape: Option<SelectionKind> = Optional(OneShape),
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
            let selection = session.selections.of(&world);
            *selection = match input.shape {
                Some(kind) => selection.converted(kind),
                None => Selection::new(selection.kind()),
            };
            let kind = selection.kind();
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
        if input.shape == Some(SelectionKind::Fuzzy) {
            lines.push(Message::new("selection.no-search").tone(Tone::Error));
        }
        Ok(Outcome::Reply(lines))
    },
};

/// A kind of selections by its name; `fuzzy` may carry a mask.
#[derive(Clone, Copy, Debug)]
pub struct OneShape;

impl Kind for OneShape {
    type Value = SelectionKind;

    fn parse(&self, text: &str, _: &dyn Caller) -> Result<SelectionKind, Fault> {
        let (name, mask) = match text.split_once('=') {
            Some((name, _)) => (name, true),
            None => (text, false),
        };
        SelectionKind::parse(&name.to_ascii_lowercase())
            .filter(|&kind| !mask || kind == SelectionKind::Fuzzy)
            .ok_or_else(|| {
                let lines = SelectionKind::ALL.iter().flat_map(|&kind| {
                    let click = Click::Run(format!("//sel {}", kind.name()));
                    [Message::text("\n"), line(kind).click(click)]
                });
                let first = Message::new("selection.sel.unknown");
                Fault::all(text, Message::join([first].into_iter().chain(lines)))
            })
    }

    fn suggest(&self, _: &dyn Caller, offers: &mut Offers<'_>) {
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
