//! `//world`: lets commands work in another world.

use soulkit::arguments;
use soulkit::command::Optional;
use soulkit::command::kind::OneWorld;
use soulkit::message::Message;

use crate::{Command, Outcome, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        world: Option<String> = Optional(OneWorld),
    }
}

pub const COMMAND: Command = Command::with(&["/world"], "souledit.world", |given, call| {
        let world = Input::read(given)?.world;
        let answer = match &world {
            Some(id) => Message::new("general.world.set").arg(id.as_str()),
            None => Message::new("general.world.own"),
        };
        call.session.change(|session| session.world = world);
        Ok(Outcome::reply(answer))
    })
.text("general.world")
.takes(Input::PARAMS);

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
