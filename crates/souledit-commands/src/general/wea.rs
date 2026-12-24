//! `//wea`: edits in protected areas, too.

use soulkit::arguments;
use soulkit::command::Optional;
use soulkit::command::kind::SWITCH;
use soulkit::message::Message;

use crate::edit::{BYPASS_SWITCH, passes_regions};
use crate::{Command, Outcome, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        on: Option<bool> = Optional(SWITCH),
    }
}

pub const COMMAND: Command = Command::with(&["/wea"], BYPASS_SWITCH, |given, call| {
        let wanted = Input::read(given)?.on;
        let on = call.session.change(|session| {
            let is_on = passes_regions(session.passes_regions, |node| call.host.may(node));
            let on = wanted.unwrap_or(!is_on);
            session.passes_regions = Some(on);
            on
        });
        Ok(Outcome::reply(Message::new(if on {
            "general.wea.on"
        } else {
            "general.wea.off"
        })))
    })
.text("general.wea")
.takes(Input::PARAMS)
.player();

#[cfg(test)]
mod tests {
    use crate::testing::Server;

    #[test]
    fn starts_from_the_permission_and_switches() {
        const ON: &str = "Protected areas do not hold up your edits.";
        let mut server = Server::new("wea");
        // Whoever has souledit.bypass.regions begins with it on.
        assert!(server.type_line("//wea")[0].starts_with("Protected areas count for your edits"));
        assert_eq!(server.type_line("//wea"), [ON]);
        assert_eq!(server.type_line("//wea on"), [ON]);
        server = Server::new("wea-off");
        server.denied.push("souledit.bypass.regions");
        assert_eq!(server.type_line("//wea"), [ON]);
    }
}
