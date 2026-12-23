//! `//cancel`: ends the running edit and drops the waiting ones.

use crate::common::args::{Optional, arguments};
use crate::common::fault::Fault;
use crate::common::kind::Word;
use crate::common::message::Message;
use crate::{Command, Outcome, SenderKind};

/// The permission to cancel the edits of others.
const OTHERS: &str = "souledit.cancel.others";

arguments! {
    struct Input {
        player: Option<String> = Optional(Word),
    }
}

pub const COMMAND: Command = Command {
    group: None,
    names: &["/cancel"],
    familiar: &[],
    permission: "souledit.cancel",
    sender: SenderKind::Any,
    text: "general.cancel",
    params: Input::PARAMS,
    run: |given, call| {
        let whose = match Input::read(given)?.player {
            None => call.sender,
            Some(_) if !call.host.may(OTHERS) => {
                return Err(Message::new("general.cancel.not-others").into());
            }
            Some(name) => call
                .host
                .player(&name)
                .ok_or_else(|| Fault::all(&name, Message::new("general.cancel.no-player")))?,
        };
        // The running edit tells its result itself.
        let lines = match call.host.cancel(whose) {
            None => vec![Message::new("general.cancel.nothing")],
            Some(0) if whose == call.sender => Vec::new(),
            Some(0) => vec![Message::new("general.cancel.done")],
            Some(waiting) => vec![Message::new("general.cancel.waiting").arg(waiting)],
        };
        Ok(Outcome::Reply(lines))
    },
};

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
