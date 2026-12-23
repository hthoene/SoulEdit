//! `/souledit version`: which build of the plugin runs on which server.

use crate::common::message::Message;
use crate::{Command, Host, Outcome};

pub const COMMAND: Command = Command {
    group: Some(&super::SOULEDIT),
    names: &["version"],
    permission: "souledit.version",
    run,
};

fn run(host: &dyn Host) -> Outcome {
    let about = host.about();
    Outcome::Reply(
        Message::new("souledit.general.version")
            .arg(about.version)
            .arg(about.format)
            .arg(about.server),
    )
}

#[cfg(test)]
mod tests {
    use crate::testing::{TestHost, reply};

    #[test]
    fn names_version_format_and_server() {
        assert_eq!(
            reply(super::COMMAND.run, &TestHost),
            "SoulEdit 1.2.3 (native) on Soulshale 0.1.0 for Minecraft 26.4.1"
        );
    }
}
