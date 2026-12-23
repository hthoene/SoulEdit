//! `//fast`: edits without history or without side effects.

use crate::common::args::{Optional, arguments};
use crate::common::kind::SWITCH;
use crate::common::message::Message;
use crate::settings::FastMode;
use crate::{Command, Outcome, SenderKind};

arguments! {
    struct Input {
        on: Option<bool> = Optional(SWITCH),
    }
}

pub const COMMAND: Command = Command {
    group: None,
    names: &["/fast"],
    familiar: &[],
    permission: "souledit.fast",
    sender: SenderKind::Any,
    text: "general.fast",
    params: Input::PARAMS,
    run: |given, call| {
        let wanted = Input::read(given)?.on;
        let on = call.session.change(|session| {
            session.fast = wanted.unwrap_or(!session.fast);
            session.fast
        });
        Ok(Outcome::reply(Message::new(
            match (on, call.settings.fast_mode) {
                (false, _) => "general.fast.off",
                (true, FastMode::NoHistory) => "general.fast.no-history",
                (true, FastMode::SideEffects) => "general.fast.side-effects",
            },
        )))
    },
};

#[cfg(test)]
mod tests {
    use crate::testing::Server;

    #[test]
    fn switches_and_says_what_it_means() {
        let server = Server::new("fast");
        assert!(server.type_line("//fast")[0].contains("cannot be undone"));
        assert!(server.type_line("//fast on")[0].contains("cannot be undone"));
        assert_eq!(server.type_line("//fast"), ["Fast mode is off."]);
        server.configure("fast.mode = \"side-effects\"");
        assert!(server.type_line("//fast")[0].contains("side effects"));
    }
}
