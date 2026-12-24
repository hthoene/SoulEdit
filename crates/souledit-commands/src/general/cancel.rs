//! `//cancel`: ends the running edit and drops the waiting ones.

use soulkit::arguments;
use soulkit::command::Optional;
use soulkit::command::caller::OnlinePlayer;
use soulkit::command::kind::OnePlayer;
use soulkit::message::{Message, Tone};

use crate::{Command, Outcome, SoulEdit};

/// The permission to cancel the edits of others.
const OTHERS: &str = "souledit.cancel.others";

arguments! {
    struct Input for SoulEdit {
        player: Option<OnlinePlayer> = Optional(OnePlayer),
    }
}

pub const COMMAND: Command = Command::with(&["/cancel"], "souledit.cancel", |given, call| {
        let whose = call.whose(Input::read(given)?.player, OTHERS)?;
        // The running edit tells its result itself, and so does work on a file.
        let has_file = call.state.schematics.cancel(whose);
        let lines = match call.host.cancel(whose) {
            None if has_file && whose == call.sender => Vec::new(),
            None if has_file => vec![Message::new("general.cancel.file")],
            None => vec![Message::new("general.cancel.nothing").tone(Tone::Error)],
            Some(0) if whose == call.sender => Vec::new(),
            Some(0) => vec![Message::new("general.cancel.done")],
            Some(waiting) => vec![Message::new("general.cancel.waiting").arg(waiting)],
        };
        Ok(Outcome::Reply(lines))
    })
.text("general.cancel")
.takes(Input::PARAMS);

#[cfg(test)]
mod tests {
    use crate::session::Sender;
    use crate::testing::Server;

    #[test]
    fn others_need_a_permission() {
        let mut server = Server::new("cancel");
        assert_eq!(server.type_line("//cancel"), ["No edit is running."]);
        server.waiting = 1;
        assert_eq!(server.type_line("//cancel"), [""; 0]);
        assert_eq!(server.type_line("//cancel other"), ["The edit is cancelled."]);
        assert_eq!(server.cancelled.get(), Some(Sender::Player(2)));
        server.waiting = 3;
        assert_eq!(server.type_line("//cancel"), ["Dropped 2 waiting edits."]);
        assert_eq!(server.type_line("//cancel nobody").len(), 3);
        server.denied.push("souledit.cancel.others");
        assert_eq!(server.type_line("//cancel other").len(), 1);
    }
}
