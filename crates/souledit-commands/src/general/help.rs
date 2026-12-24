//! `//help`: lists the commands or explains one, from their descriptions.

use soulkit::arguments;
use soulkit::command::help::{self, OneTopic, Topic};
use soulkit::command::kind::PAGE;
use soulkit::command::{Optional, Setting, Switch};
use soulkit::message::Message;

use crate::{COMMANDS, Command, Handler, Outcome, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        subcommands: bool = Switch('s'),
        page: Option<usize> = Setting('p', PAGE),
        command: Option<Topic<SoulEdit, Handler>> = Optional(OneTopic(|| COMMANDS)),
    }
}

pub const COMMAND: Command = Command::with(&["/help"], "souledit.help", |given, call| {
    let input = Input::read(given)?;
    if let Some(Topic::Command(command)) = &input.command
        && input.subcommands
        && call.host.may(command.permission)
    {
        return Err(Message::new("general.help.no-subcommands").into());
    }
    let (topic, again) = (input.command.as_ref(), call.command.typed());
    Ok(Outcome::Reply(help::show(
        COMMANDS, topic, input.page, &again, call.host,
    )?))
})
.text("general.help")
.takes(Input::PARAMS);

#[cfg(test)]
mod tests {
    use crate::testing::Server;

    #[test]
    fn lists_only_what_the_sender_may_use() {
        let mut server = Server::new("help-list");
        let shown = server.type_line("//help");
        assert_eq!(shown.len(), 10);
        assert!(server.type_line("//help -p 99")[0].starts_with("The last page is "));
        assert_eq!(server.type_line("/souledit").len(), 6);
        assert_eq!(server.type_line("//help -s we").len(), 6);
        server.denied.push("souledit.status");
        assert_eq!(server.type_line("/souledit").len(), 5);
        assert_eq!(server.type_line("//help se status"), ["Unknown command."]);
        assert_eq!(server.type_line("//help moon")[1], "//help moon ← here");
    }

    #[test]
    fn explains_a_command_with_its_arguments() {
        let server = Server::new("help-one");
        assert_eq!(
            server.type_line("/souledit help //limit"),
            [
                "//limit [blocks]",
                "Sets how many blocks an edit of yours may change.",
                "blocks – a whole number from -1 to 9223372036854775807",
                "Permission: souledit.limit",
            ]
        );
        let search = server.type_line("//help searchitem");
        assert_eq!(search[2], "Also: //search, //l");
        assert!(search.iter().any(|line| line.starts_with("-p – Shows another page. ")));
        assert_eq!(server.type_line("//help -s //limit").len(), 1);
    }
}
