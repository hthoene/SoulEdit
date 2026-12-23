//! `//world`: lets commands work in another world.

use crate::common::args::{Optional, arguments};
use crate::common::kind::OneWorld;
use crate::common::message::Message;
use crate::{Command, Outcome, SenderKind};

arguments! {
    struct Input {
        world: Option<String> = Optional(OneWorld),
    }
}

pub const COMMAND: Command = Command {
    group: None,
    names: &["/world"],
    familiar: &[],
    permission: "souledit.world",
    sender: SenderKind::Any,
    text: "general.world",
    params: Input::PARAMS,
    run: |given, call| {
        let world = Input::read(given)?.world;
        let answer = match &world {
            Some(id) => Message::new("general.world.set").arg(id.as_str()),
            None => Message::new("general.world.own"),
        };
        call.session.change(|session| session.world = world);
        Ok(Outcome::reply(answer))
    },
};

#[cfg(test)]
mod tests {
    use crate::testing::Server;

    #[test]
    fn the_world_is_remembered_by_its_id() {
        let server = Server::new("world");
        let world = || server.state.sessions.get(server.sender).with(|s| s.world.clone());
        assert_eq!(server.type_line("//world world_nether"), ["Commands now work in minecraft:the_nether."]);
        assert_eq!(world().as_deref(), Some("minecraft:the_nether"));
        assert_eq!(server.type_line("//world moon").len(), 3);
        assert!(world().is_some());
        server.type_line("//world");
        assert_eq!(world(), None);
    }
}
