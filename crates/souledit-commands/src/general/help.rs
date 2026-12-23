//! `//help`: lists the commands or explains one, from their descriptions.

use crate::common::args::{Optional, Role, Setting, Switch, arguments};
use crate::common::caller::Caller;
use crate::common::fault::Fault;
use crate::common::kind::{AnyKind, Kind, PAGE, Rest};
use crate::common::message::{Click, Message, Tone};
use crate::common::page::page;
use crate::common::suggest::Offers;
use crate::{Command, Group, Host, Outcome, SenderKind, commands};

arguments! {
    struct Input {
        subcommands: bool = Switch('s'),
        page: Option<usize> = Setting('p', PAGE),
        command: Option<Topic> = Optional(TopicName),
    }
}

pub const COMMAND: Command = Command {
    group: None,
    names: &["/help"],
    familiar: &[],
    permission: "souledit.help",
    sender: SenderKind::Any,
    text: "general.help",
    params: Input::PARAMS,
    run: |given, call| {
        let input = Input::read(given)?;
        let may = |command: &Command| call.host.may(command.permission);
        let (list, title, again) = match input.command {
            Some(Topic::Command(command)) if !may(command) => {
                return Err(Message::new("common.unknown-command").into());
            }
            Some(Topic::Command(_)) if input.subcommands => {
                return Err(Message::new("general.help.no-subcommands").into());
            }
            Some(Topic::Command(command)) => return Ok(Outcome::Reply(explain(command))),
            Some(Topic::Group(group)) => {
                let name = format!("/{}", group.names[0]);
                let again = format!("{} {}", call.command.typed(), group.names[0]);
                let title = Message::new("general.help.group").arg(name);
                (members(group, call.host), title, again)
            }
            None => (
                sorted(commands().filter(|command| may(command))),
                Message::new("general.help.title"),
                call.command.typed(),
            ),
        };
        Ok(Outcome::Reply(page(
            title,
            &list,
            input.page,
            &again,
            |command| overview(command),
        )?))
    },
};

/// The commands of a group the sender may use.
pub fn group_overview(group: &'static Group, host: &dyn Host) -> Vec<Message> {
    let list = members(group, host);
    if list.is_empty() {
        return vec![Message::new("common.unknown-command").tone(Tone::Error)];
    }
    let name = format!("/{}", group.names[0]);
    let title = Message::new("general.help.group").arg(name).tone(Tone::Accent);
    let lines = list.into_iter().map(overview);
    std::iter::once(title).chain(lines).collect()
}

fn members(group: &'static Group, host: &dyn Host) -> Vec<&'static Command> {
    let members = commands().filter(|command| command.group == Some(group));
    sorted(members.filter(|command| host.may(command.permission)))
}

fn sorted(commands: impl Iterator<Item = &'static Command>) -> Vec<&'static Command> {
    let mut list: Vec<_> = commands.collect();
    list.sort_by_cached_key(|command| command.typed().trim_start_matches('/').to_owned());
    list
}

/// A command in one line.
fn overview(command: &'static Command) -> Message {
    Message::new("general.help.line")
        .arg(usage(command))
        .arg(command.help().tone(Tone::Quiet))
}

fn usage(command: &Command) -> Message {
    let typed = command.typed();
    Message::text(format!("{typed}{}", command.usage()))
        .tone(Tone::Accent)
        .click(Click::Suggest(format!("{typed} ")))
}

/// Everything about a command.
fn explain(command: &'static Command) -> Vec<Message> {
    let mut lines = vec![usage(command), command.help()];
    let aliases: Vec<String> = command
        .names
        .iter()
        .skip(1)
        .chain(command.familiar)
        .map(|name| format!("/{name}"))
        .collect();
    if !aliases.is_empty() {
        lines.push(Message::new("general.help.aliases").arg(aliases.join(", ")));
    }
    for param in command.params {
        let name = Message::text(param.name).tone(Tone::Accent);
        let kind = param.shape.kind().map(AnyKind::explain);
        let line = match (param.shape.role(), kind) {
            (Role::Ignored(_), _) => continue,
            (Role::Switch(letter) | Role::Setting(letter), kind) => {
                let flag = Message::text(format!("-{letter}")).tone(Tone::Accent);
                let line = Message::new("general.help.line")
                    .arg(flag)
                    .arg(command.flag_help(letter));
                match kind {
                    Some(kind) => Message::join([line, Message::text(" "), kind.tone(Tone::Quiet)]),
                    None => line,
                }
            }
            (_, Some(kind)) => Message::new("general.help.line").arg(name).arg(kind),
            (_, None) => continue,
        };
        lines.push(line);
    }
    lines.push(
        Message::new("general.help.permission")
            .arg(command.permission)
            .tone(Tone::Quiet),
    );
    lines
}

/// What help is asked about.
#[derive(Clone, Copy, Debug)]
enum Topic {
    Command(&'static Command),
    Group(&'static Group),
}

/// The name of a command or group, with or without slashes: `//set`, `schem load`.
#[derive(Clone, Copy, Debug)]
struct TopicName;

impl Kind for TopicName {
    type Value = Topic;

    fn parse(&self, text: &str, _: &dyn Caller) -> Result<Topic, Fault> {
        let mut words = text.split_whitespace();
        let first = words.next().unwrap_or_default();
        let group = commands()
            .filter_map(|command| command.group)
            .find(|group| {
                let name = first.trim_start_matches('/');
                group.names.contains(&name) || group.familiar.contains(&name)
            });
        let found = match (group, words.next()) {
            (Some(group), None) => Some(Topic::Group(group)),
            (Some(group), Some(second)) => commands()
                .find(|c| c.group == Some(group) && c.names.contains(&second))
                .map(Topic::Command),
            (None, _) => {
                // `/size` and `//size` are two commands.
                let exactly = |command: &&'static Command| {
                    command.group.is_none()
                        && command.names.iter().any(|name| {
                            first.strip_prefix('/').is_some_and(|first| first == *name)
                        })
                };
                let similar = |command: &&'static Command| {
                    let own = command.group.is_none() && command.is_called(first);
                    own || command.familiar.contains(&first.trim_start_matches('/'))
                };
                commands()
                    .find(exactly)
                    .or_else(|| commands().find(similar))
                    .map(Topic::Command)
            }
        };
        found.ok_or_else(|| Fault::all(text, Message::new("common.unknown-command")))
    }

    fn suggest(&self, _: &dyn Caller, offers: &mut Offers<'_>) {
        for command in commands() {
            offers.add(&command.typed());
            offers.add(command.typed().trim_start_matches('/'));
        }
    }

    fn explain(&self) -> Message {
        Message::new("general.help.topic")
    }

    fn rest(&self) -> Rest {
        Rest::ButFlags
    }
}

#[cfg(test)]
mod tests {
    use crate::testing::Server;

    #[test]
    fn lists_only_what_the_sender_may_use() {
        let mut server = Server::new("help-list");
        let shown = server.type_line("//help");
        assert_eq!(shown.len(), 10);
        assert!(server.type_line("//help -p 99")[0].starts_with("The last page is "));
        assert_eq!(server.type_line("/souledit").len(), 5);
        assert_eq!(server.type_line("//help -s we").len(), 5);
        server.denied.push("souledit.status");
        assert_eq!(server.type_line("/souledit").len(), 4);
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
