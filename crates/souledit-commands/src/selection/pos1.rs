//! `//pos1`: sets the first position.

use crate::common::args::{Optional, arguments};
use crate::common::kind::Coordinates;
use crate::common::message::Message;
use crate::session::Which;
use crate::{Answer, Call, Command, Outcome, SenderKind};
use souledit_core::common::pos::BlockPos;

arguments! {
    struct Input {
        coordinates: Option<BlockPos> = Optional(Coordinates),
    }
}

pub const COMMAND: Command = Command {
    group: None,
    names: &["/pos1"],
    familiar: &[],
    permission: "souledit.selection.pos",
    sender: SenderKind::Any,
    text: "selection.pos1",
    params: Input::PARAMS,
    run: |given, call| set(call, Which::First, Input::read(given)?.coordinates),
};

/// Sets a position to a block or to where the player stands.
pub fn set(call: &Call<'_>, which: Which, at: Option<BlockPos>) -> Answer {
    let at = at.or_else(|| call.host.position());
    let at = at.ok_or_else(|| Message::new("selection.needs-coordinates"))?;
    let world = call.world()?;
    let (new, shape) = call.session.change(|session| {
        let selection = session.selections.of(&world);
        (selection.set(which, at), selection.shape())
    });
    let shown = format!("{}, {}, {}", at.x, at.y, at.z);
    let answer = match (which, new) {
        (Which::First, true) => Message::new("selection.first"),
        (Which::Second, true) => Message::new("selection.second"),
        (Which::First, false) => Message::new("selection.first-same"),
        (Which::Second, false) => Message::new("selection.second-same"),
    };
    let answer = answer.arg(shown);
    Ok(Outcome::reply(match shape {
        Ok(shape) if new => Message::join([
            answer,
            Message::new("selection.volume").arg(shape.bounds().volume()),
        ]),
        _ => answer,
    }))
}

#[cfg(test)]
mod tests {
    use crate::session::Sender;
    use crate::testing::Server;

    #[test]
    fn positions_belong_to_a_world_and_tell_the_volume() {
        let mut server = Server::new("pos");
        assert_eq!(server.type_line("//pos1"), ["First position: 10, 64, -5."]);
        assert_eq!(
            server.type_line("//pos2 ~1,~,~-1"),
            ["Second position: 11, 64, -6. Selected blocks: 4."]
        );
        assert_eq!(
            server.type_line("//pos2 11,64,-6"),
            ["The second position is already 11, 64, -6."]
        );
        server.type_line("//world world_nether");
        assert_eq!(server.type_line("//pos2"), ["Second position: 10, 64, -5."]);
        let session = server.state.sessions.get(server.sender);
        let shape = |world: &str| session.with(|s| s.selections.shape(world).map(|s| s.bounds()));
        assert_eq!(shape("minecraft:overworld").unwrap().volume(), 4);
        assert!(shape("minecraft:the_nether").is_err());

        server.sender = Sender::Console;
        server.state.start(std::time::SystemTime::now()).unwrap();
        assert!(server.type_line("//pos1")[0].contains("coordinates"));
        assert!(server.type_line("//pos1 1,2,3")[0].contains("//world"));
        server.type_line("//world overworld");
        assert_eq!(server.type_line("//pos1 1,2,3"), ["First position: 1, 2, 3."]);
    }
}
