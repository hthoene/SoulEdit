//! `/souledit version`: which build of the plugin runs on which server.

use crate::common::message::Message;
use crate::{Command, Outcome, SenderKind};

pub const COMMAND: Command = Command {
    group: Some(&super::SOULEDIT),
    names: &["version"],
    familiar: &[],
    permission: "souledit.version",
    sender: SenderKind::Any,
    text: "general.version",
    params: &[],
    run: |_, call| {
        let about = call.host.about();
        Ok(Outcome::reply(
            Message::new("general.version")
                .arg(about.version)
                .arg(about.format)
                .arg(about.server),
        ))
    },
};

#[cfg(test)]
mod tests {
    use crate::testing::Server;

    #[test]
    fn names_version_format_and_server() {
        let server = Server::new("version");
        let answer = ["SoulEdit 1.2.3 (native) on Soulshale 0.1.0 for Minecraft 26.4.1"];
        for line in ["/souledit version", "/se version", "//se version", "/we version"] {
            assert_eq!(server.type_line(line), answer);
        }
    }

    #[test]
    fn familiar_names_can_be_switched_off() {
        let server = Server::new("familiar");
        assert!(server.state.roots().contains_key("worldedit"));
        server.configure("commands.familiar-names = false");
        let roots = server.state.roots();
        assert!(!roots.contains_key("worldedit") && roots.contains_key("souledit"));
    }
}
