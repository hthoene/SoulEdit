//! `//limits`: which limits hold for a player, and by which groups.

use soulkit::arguments;
use soulkit::command::Optional;
use soulkit::command::caller::{OnlinePlayer, Sender};
use soulkit::command::kind::OnePlayer;
use soulkit::message::{Message, Tone};

use crate::limits::{Limit, UNLIMITED, UNRESTRICTED};
use crate::{Command, Outcome, SoulEdit};

/// The permission to see the limits of others.
const OTHERS: &str = "souledit.limits.others";

arguments! {
    struct Input for SoulEdit {
        player: Option<OnlinePlayer> = Optional(OnePlayer),
    }
}

pub const COMMAND: Command = Command::with(&["/limits"], "souledit.limits", |given, call| {
        let (whose, name) = match Input::read(given)?.player {
            None => (call.sender, Message::new("general.limits.you")),
            Some(player) => (Sender::Player(player.id), Message::text(player.name)),
        };
        if whose != call.sender && !call.host.may(OTHERS) {
            return Err(Message::new("general.limits.not-others").into());
        }
        let may = |node: &str| call.host.has(whose, node);
        let groups = &call.settings.limits;
        let limits = groups.of(may);

        let mut lines = vec![Message::new("general.limits.title").arg(name).tone(Tone::Neutral).heading()];
        let mut tell = |text: &'static str, value: Message| {
            lines.push(Message::new(text).arg(value.tone(Tone::Value)).tone(Tone::Label));
        };
        if !may(UNRESTRICTED) {
            tell("general.limits.group", groups.names(may).join(", ").into());
        }
        for &(limit, text) in Limit::ALL {
            tell(text, match limits.get(limit) {
                UNLIMITED => Message::new("general.limits.none"),
                value => value.into(),
            });
        }
        let (own, masks, transform) = call
            .state
            .sessions
            .get(whose)
            .with(|session| {
                let transform = session.global_transform.as_ref();
                let transform = transform.map(|transform| transform.text.clone());
                (session.change_limit, session.global_masks.clone(), transform)
            });
        if let Some(own) = own.filter(|own| *own < limits.get(Limit::Changes)) {
            tell("general.limits.own", own.into());
        }
        for (mask, text) in [
            (masks.target, "general.limits.global-mask"),
            (masks.source, "general.limits.global-source-mask"),
        ] {
            if let Some(mask) = mask {
                tell(text, mask.text.into());
            }
        }
        if let Some(transform) = transform {
            tell("general.limits.global-transform", transform.into());
        }
        Ok(Outcome::Reply(lines))
    })
.text("general.limits")
.takes(Input::PARAMS);

#[cfg(test)]
mod tests {
    use crate::limits::UNRESTRICTED;
    use crate::testing::Server;

    #[test]
    fn shows_own_limits_and_those_of_others() {
        let mut server = Server::new("limits");
        server.configure("limits.newbie.max-changes = 500\nlimits.builder.max-changes = -1");
        let lines = server.type_line("//limits");
        assert_eq!(lines[1], "Blocks changed by an edit: no limit");
        assert!(lines.contains(&"Days of history: 7".to_owned()));

        server.denied.extend([UNRESTRICTED, "souledit.limit.builder"]);
        server.type_line("//limit 20");
        let lines = server.type_line("//limits");
        assert_eq!(lines[1..3], ["Groups: newbie", "Blocks changed by an edit: 500"]);
        assert_eq!(lines.last().unwrap(), "Set with //limit: 20 blocks");

        let other = server.type_line("//limits other");
        assert_eq!(other[1..3], ["Groups: default", "Blocks changed by an edit: 10000000"]);
        server.others_have.extend(["souledit.limit.newbie", "souledit.limit.builder"]);
        let other = server.type_line("//limits other");
        assert_eq!(other[1..3], ["Groups: builder, newbie", "Blocks changed by an edit: no limit"]);
        server.denied.push("souledit.limits.others");
        assert_eq!(server.type_line("//limits other")[0], "You may only see your own limits.");
    }
}
