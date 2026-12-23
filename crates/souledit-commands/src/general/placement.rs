//! `/placement`: where commands build that build "where you are".

use crate::common::args::{Optional, Or, Required, arguments};
use crate::common::kind::{Choice, Offset, Whole};
use crate::common::message::Message;
use crate::session::{Anchor, Placement};
use crate::{Command, Outcome, SenderKind};

/// The anchors by name. `here` gets its place when it is typed.
const ANCHORS: Choice<Anchor> = Choice(&[
    (&["player"], Anchor::Player),
    (&["pos1"], Anchor::Pos1),
    (&["here"], Anchor::Here([0; 3])),
    (&["min"], Anchor::Min),
    (&["max"], Anchor::Max),
    (&["center"], Anchor::Center),
    (&["world"], Anchor::World),
]);

arguments! {
    struct Input {
        anchor: Anchor = Required(ANCHORS),
        count: i32 = Or(Whole(i32::MIN, i32::MAX), "1"),
        offset: Option<[i32; 3]> = Optional(Offset),
    }
}

pub const COMMAND: Command = Command {
    group: None,
    names: &["placement"],
    familiar: &[],
    permission: "souledit.placement",
    sender: SenderKind::Any,
    text: "general.placement",
    params: Input::PARAMS,
    run: |given, call| {
        let input = Input::read(given)?;
        let position = call.host.position();
        let anchor = match (input.anchor, position) {
            (Anchor::Here(_), Some(at)) => Anchor::Here([at.x, at.y, at.z]),
            (Anchor::Here(_) | Anchor::Player, None) => {
                return Err(Message::new("common.players-only").into());
            }
            (anchor, _) => anchor,
        };
        let offset = input.offset.unwrap_or_default();
        let placement = Placement {
            anchor,
            offset: offset.map(|step| step.saturating_mul(input.count)),
        };
        call.session.change(|session| session.placement = placement);
        Ok(Outcome::reply(describe(placement)))
    },
};

/// Says where a placement is.
pub fn describe(placement: Placement) -> Message {
    let list = |[x, y, z]: [i32; 3]| Message::text(format!("{x}, {y}, {z}"));
    let anchor = match placement.anchor {
        Anchor::Player => Message::new("general.placement.player"),
        Anchor::Pos1 => Message::new("general.placement.pos1"),
        Anchor::Min => Message::new("general.placement.min"),
        Anchor::Max => Message::new("general.placement.max"),
        Anchor::Center => Message::new("general.placement.center"),
        Anchor::World => list([0; 3]),
        Anchor::Here(at) => list(at),
    };
    if placement.offset == [0; 3] {
        Message::new("general.placement.set").arg(anchor)
    } else {
        Message::new("general.placement.moved")
            .arg(anchor)
            .arg(list(placement.offset))
    }
}

#[cfg(test)]
mod tests {
    use crate::session::Sender;
    use crate::testing::Server;

    #[test]
    fn anchors_can_be_moved() {
        let mut server = Server::new("placement");
        let shown = |line: &str| server.type_line(line)[0].clone();
        assert_eq!(shown("/placement here"), "Commands now build at 10, 64, -5.");
        assert_eq!(
            shown("/placement world 5 up"),
            "Commands now build at 0, 0, 0, moved by 0, 5, 0."
        );
        assert_eq!(
            shown("/placement min -2 1,0,3"),
            "Commands now build at the lowest corner of the selection, moved by -2, 0, -6."
        );
        assert_eq!(shown("/placement max up"), shown("/placement max 1 up"));
        assert_eq!(shown("/placement moon"), "Choose one of: player, pos1, here, min, max, center, world.");

        server.sender = Sender::Console;
        server.state.start(std::time::SystemTime::now()).unwrap();
        assert!(server.type_line("/placement here")[0].starts_with("Only players"));
        assert!(server.type_line("/placement pos1")[0].contains("first position"));
    }
}
