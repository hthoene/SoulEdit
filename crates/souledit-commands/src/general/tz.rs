//! `/souledit tz`: the time zone of the dates in `/snapshot`.

use souledit_core::snapshot::Zone;
use soulkit::arguments;
use soulkit::command::Required;
use soulkit::command::kind::Word;
use soulkit::message::{Message, Tone};

use crate::{Command, Outcome, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        timezone: String = Required(Word),
    }
}

pub const COMMAND: Command = Command::with(&["tz"], "souledit.timezone", |given, call| {
        let name = Input::read(given)?.timezone;
        let slot = std::sync::Arc::clone(&call.session);
        // The names are files.
        Ok(Outcome::Later(Box::new(move |_| {
            let Some(zone) = Zone::known(&name) else {
                return vec![Message::new("general.tz.unknown").arg(name).tone(Tone::Error)];
            };
            let now = jiff::Timestamp::now().to_zoned_datetime(zone);
            slot.change(|session| session.time_zone = Some(name.clone()));
            let now = now.strftime("%Y-%m-%d %H:%M").to_string();
            vec![Message::new("general.tz.set").arg(name).arg(now)]
        })))
    })
.within(&super::SOULEDIT)
.text("general.tz")
.takes(Input::PARAMS);

#[cfg(test)]
mod tests {
    use crate::testing::Server;

    #[test]
    fn a_time_zone_is_remembered_if_it_exists() {
        let server = Server::new("tz");
        let zone = || server.state.sessions.get(server.sender).with(|s| s.time_zone.clone());
        assert!(server.type_line("/souledit tz Mars/Base")[0].starts_with("There is no time zone Mars/Base."));
        assert_eq!(zone(), None);
        assert!(server.type_line("/we tz +02:00")[0].starts_with("Your time zone is now +02:00"));
        assert_eq!(zone().as_deref(), Some("+02:00"));
    }
}
