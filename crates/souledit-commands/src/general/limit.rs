//! `//limit`: how many blocks an edit of this session may change.

use soulkit::arguments;
use soulkit::command::{Fault, Optional};
use soulkit::command::kind::Whole;
use soulkit::message::Message;

use crate::limits::{Limit, UNLIMITED};
use crate::{Command, Outcome, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        blocks: Option<i64> = Optional(Whole(-1, i64::MAX)),
    }
}

pub const COMMAND: Command = Command::with(&["/limit"], "souledit.limit", |given, call| {
        let own = Input::read(given)?
            .blocks
            .map(|blocks| u64::try_from(blocks).unwrap_or(UNLIMITED));
        let groups = call.limits().get(Limit::Changes);
        if own.is_some_and(|own| own > groups) {
            let what = Message::new("general.limit.too-high").arg(groups);
            return Err(Fault::end(what).into());
        }
        call.session.change(|session| session.change_limit = own);
        Ok(Outcome::reply(match own.unwrap_or(groups) {
            UNLIMITED => Message::new("general.limit.none"),
            blocks => Message::new("general.limit.set").arg(blocks),
        }))
    })
.text("general.limit")
.takes(Input::PARAMS);

#[cfg(test)]
mod tests {
    use crate::limits::UNRESTRICTED;
    use crate::testing::Server;

    #[test]
    fn a_player_can_only_go_below_the_groups() {
        let mut server = Server::new("limit");
        assert_eq!(server.type_line("//limit"), ["Edits change any number of blocks."]);
        assert_eq!(server.type_line("//limit -1"), ["Edits change any number of blocks."]);
        server.denied.push(UNRESTRICTED);
        assert_eq!(server.type_line("//limit 500"), ["Edits change at most 500 blocks."]);
        assert_eq!(server.type_line("//limit 10000001")[0], "At most 10000000 blocks are allowed for you.");
        assert_eq!(server.type_line("//limit -1").len(), 3);
        assert_eq!(server.type_line("//limit"), ["Edits change at most 10000000 blocks."]);
    }
}
