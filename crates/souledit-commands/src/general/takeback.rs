//! `/souledit takeback`: gives a world the history of the one that had its name before.

use std::sync::Arc;

use soulkit::arguments;
use soulkit::command::Required;
use soulkit::command::kind::OneWorld;
use soulkit::message::{Message, Tone};

use crate::{Command, Outcome, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        world: String = Required(OneWorld),
    }
}

pub const COMMAND: Command = Command::with(&["takeback"], "souledit.takeback", |given, call| {
        let world = Input::read(given)?.world;
        let state = Arc::clone(call.state);
        Ok(Outcome::Later(Box::new(move |_| {
            if !state.worlds.take_back(&world) {
                return vec![Message::new("general.takeback.none").arg(world).tone(Tone::Error)];
            }
            vec![match state.worlds.save() {
                Ok(()) => Message::new("general.takeback.done").arg(world),
                Err(error) => Message::new("history.unusable").arg(error.to_string()).tone(Tone::Error),
            }]
        })))
    })
.within(&super::SOULEDIT)
.text("general.takeback")
.takes(Input::PARAMS);

#[cfg(test)]
mod tests {
    use crate::testing::Server;

    #[test]
    fn it_needs_another_world_from_before() {
        let server = Server::new("takeback");
        let id = "minecraft:overworld";
        server.state.worlds.loaded(id, 1, |_| false);
        let line = "/souledit takeback minecraft:overworld";
        assert!(server.type_line(line)[0].starts_with("No other world"));
        server.state.worlds.loaded(id, 2, |_| false);
        assert!(server.type_line(line)[0].starts_with("minecraft:overworld has the history"));
        assert_eq!(server.state.worlds.key(id), id);
    }
}
