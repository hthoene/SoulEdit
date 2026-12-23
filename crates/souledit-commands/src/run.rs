//! Runs commands: checks the sender, reads the line, turns failures into messages.

use std::sync::Arc;

use souledit_core::common::context::Context;
use souledit_core::common::pos::BlockPos;

use crate::common::args::Reader;
use crate::common::fault::Fault;
use crate::common::message::{Click, Message, Tone};
use crate::common::spec::SenderKind;
use crate::common::suggest::{self, Suggestions};
use crate::limits::{Limit, Limits};
use crate::session::{Sender, Slot, Waiting, Which};
use crate::settings::Settings;
use crate::{Command, Failure, Group, Host, Outcome, Root, State, brush, general, selection};

/// How long a command waits for `//confirm`.
const CONFIRM_MS: u64 = 30_000;

/// What a command gets besides its arguments.
#[derive(Clone)]
pub struct Call<'a> {
    /// The server.
    pub host: &'a dyn Host,
    /// Who runs the command.
    pub sender: Sender,
    /// What lives as long as the plugin.
    pub state: &'a Arc<State>,
    /// The settings at the start of the command.
    pub settings: Arc<Settings>,
    /// The session of the sender.
    pub session: Arc<Slot>,
    /// The command that runs.
    pub command: &'static Command,
    /// Everything behind its name, as typed.
    pub line: &'a str,
    confirmed: bool,
}

impl std::fmt::Debug for Call<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Call")
            .field("sender", &self.sender)
            .field("command", &self.command.names)
            .finish_non_exhaustive()
    }
}

impl Call<'_> {
    /// The limits of the sender's groups.
    pub fn limits(&self) -> Limits {
        self.settings.limits.of(|node| self.host.may(node))
    }

    /// How many blocks an edit may change: the limit of the groups or the lower one the player
    /// has set.
    pub fn change_limit(&self) -> u64 {
        let own = self.session.with(|session| session.change_limit);
        let groups = self.limits().get(Limit::Changes);
        own.map_or(groups, |own| own.min(groups))
    }

    /// The id of the world the command works in: that of `//world` or the one the sender is in.
    pub fn world(&self) -> Result<String, Message> {
        let chosen = self.session.with(|session| session.world.clone());
        chosen
            .or_else(|| self.host.world())
            .ok_or_else(|| Message::new("common.needs-world"))
    }

    /// Whom a command is about: the player it names, which needs a permission of its own, or the
    /// sender.
    pub fn whose(&self, name: Option<String>, permission: &str) -> Result<Sender, Failure> {
        let Some(name) = name else {
            return Ok(self.sender);
        };
        if !self.host.may(permission) {
            return Err(Message::new("common.not-others").into());
        }
        let player = self.host.player(&name);
        Ok(player.ok_or_else(|| Fault::all(&name, Message::new("common.no-player")))?)
    }

    /// What the patterns and masks of the command refer to.
    pub fn context(&self) -> Result<&Context, Message> {
        let context = self.host.context();
        context.ok_or_else(|| Message::new("common.starting"))
    }

    /// Lets a command go on only after `//confirm`. `why` says what is about to happen.
    pub fn confirm(&self, why: impl FnOnce() -> Message) -> Result<(), Failure> {
        if self.confirmed {
            Ok(())
        } else {
            Err(Failure::Confirm(why()))
        }
    }
}

/// Runs a command. `line` is everything behind its name.
pub fn run(
    command: &'static Command,
    line: &str,
    sender: Sender,
    state: &Arc<State>,
    host: &dyn Host,
) -> Outcome {
    match attempt(command, line, sender, state, host, false) {
        Ok(outcome) => outcome,
        Err(Failure::Confirmed(command, line)) => {
            match attempt(command, &line, sender, state, host, true) {
                Ok(outcome) => outcome,
                Err(failure) => explain(command, &line, failure),
            }
        }
        Err(failure) => explain(command, line, failure),
    }
}

/// Whether the item of the wand works as one for a player now.
pub fn is_wand_on(sender: Sender, state: &State, host: &dyn Host) -> bool {
    let session = state.sessions.get(sender);
    session.is_ready()
        && !session.with(|session| session.selections.wand_off)
        && host.may(selection::WAND.permission)
}

/// A click on a block with the wand.
pub fn click(
    which: Which,
    at: BlockPos,
    sender: Sender,
    state: &Arc<State>,
    host: &dyn Host,
) -> Outcome {
    prepare(&selection::WAND, "", sender, state, host)
        .and_then(|call| selection::click(&call, which, at))
        .unwrap_or_else(|failure| explain(&selection::WAND, "", failure))
}

/// Whether a kind of item is a brush of a player.
pub fn is_bound(item: &str, sender: Sender, state: &State) -> bool {
    let session = state.sessions.get(sender);
    session.with(|session| session.bindings.contains_key(item))
}

/// A right click with an item that is a brush.
pub fn use_brush(item: &str, sender: Sender, state: &Arc<State>, host: &dyn Host) -> Outcome {
    let session = state.sessions.get(sender);
    let Some(binding) = session.with(|session| session.bindings.get(item).cloned()) else {
        return Outcome::Reply(Vec::new());
    };
    let hint = |what: Message| Outcome::Hint(what.tone(Tone::Error));
    let Some(brush) = brush::named(&binding.brush) else {
        return hint(Message::new("brush.gone").arg(binding.brush));
    };
    if !host.may(brush.command.permission) {
        return hint(Message::new("brush.not-allowed"));
    }
    let edit = prepare(&brush.command, &binding.line, sender, state, host)
        .and_then(|call| brush::stroke(&call, brush, &binding));
    match edit {
        Ok(Some(edit)) => Outcome::Edit(edit),
        Err(Failure::Typed(Fault { what, .. }) | Failure::Refused(what)) => hint(what),
        // A brush asks for no confirmation.
        Ok(None) | Err(Failure::Confirm(_) | Failure::Confirmed(..)) => Outcome::Reply(Vec::new()),
    }
}

/// Checks whether the sender may run a command and collects what it works with.
fn prepare<'a>(
    command: &'static Command,
    line: &'a str,
    sender: Sender,
    state: &'a Arc<State>,
    host: &'a dyn Host,
) -> Result<Call<'a>, Failure> {
    let settings = state.settings();
    match sender {
        Sender::Console | Sender::Player(_) if !host.may(command.permission) => {
            return Err(Message::new("common.unknown-command").into());
        }
        Sender::Block(..) | Sender::Entity(_) if !settings.command_blocks => {
            return Err(Message::new("common.no-command-blocks").into());
        }
        _ => {}
    }
    if command.sender == SenderKind::Player && !matches!(sender, Sender::Player(_)) {
        return Err(Message::new("common.players-only").into());
    }
    let session = state.sessions.get(sender);
    if !session.is_ready() {
        return Err(Message::new("common.session-loading").into());
    }
    Ok(Call {
        host,
        sender,
        state,
        settings,
        session,
        command,
        line,
        confirmed: false,
    })
}

fn attempt(
    command: &'static Command,
    line: &str,
    sender: Sender,
    state: &Arc<State>,
    host: &dyn Host,
    confirmed: bool,
) -> Result<Outcome, Failure> {
    let mut call = prepare(command, line, sender, state, host)?;
    call.confirmed = confirmed;
    let mut reader = Reader::new(command.params, line, host)?;
    let answer = (command.run)(&mut reader, &call);
    if let Err(Failure::Confirm(_)) = &answer {
        let waiting = Waiting {
            command,
            line: line.to_owned(),
            until_ms: host.now_ms().saturating_add(CONFIRM_MS),
        };
        call.session
            .change(|session| session.waiting = Some(waiting));
    }
    answer
}

fn explain(command: &Command, line: &str, failure: Failure) -> Outcome {
    let lines = match failure {
        Failure::Typed(fault) => explain_fault(command, line, &fault),
        Failure::Confirm(why) => {
            let click = Message::text("//confirm")
                .tone(Tone::Accent)
                .click(Click::Run("//confirm".to_owned()));
            vec![
                why.tone(Tone::Error),
                Message::new("common.confirm")
                    .arg(click)
                    .arg(CONFIRM_MS / 1000),
            ]
        }
        Failure::Refused(message) => vec![message.tone(Tone::Error)],
        // Only `//confirm` says so, and what it has confirmed is never `//confirm`.
        Failure::Confirmed(..) => Vec::new(),
    };
    Outcome::Reply(lines)
}

fn explain_fault(command: &Command, line: &str, fault: &Fault) -> Vec<Message> {
    let typed = command.typed();
    let usage = Message::text(format!("{typed}{}", command.usage()))
        .tone(Tone::Accent)
        .click(Click::Suggest(format!("{typed} ")));
    vec![
        fault.what.clone().tone(Tone::Error),
        fault.mark(&typed, line),
        Message::new("common.usage").arg(usage),
    ]
}

/// Runs a group without a command behind it: lists its commands.
pub fn run_group(group: &'static Group, host: &dyn Host) -> Outcome {
    Outcome::Reply(general::group_overview(group, host))
}

/// What can stand at the end of a command. `line` is everything behind its name.
pub fn suggest(command: &Command, line: &str, host: &dyn Host) -> Suggestions {
    if host.may(command.permission) {
        suggest::suggest(command.params, line, host)
    } else {
        Suggestions::default()
    }
}

impl Root<crate::Handler> {
    /// The command a line runs, and where its arguments start. `rest` is everything behind the
    /// first word.
    pub fn command(&self, rest: &str) -> Option<(&'static Command, usize)> {
        match self {
            Self::Command(command) => Some((command, 0)),
            Self::Group(_, commands) => {
                let (name, _) = rest.split_once(' ')?;
                let command = commands.iter().find(|c| c.names.contains(&name))?;
                Some((command, name.len() + 1))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::common::args::{Param, Required};
    use crate::common::kind::Whole;
    use crate::testing::Server;
    use crate::{Answer, Command, Outcome, SenderKind};

    use super::*;

    static DELETE: Command = Command {
        group: None,
        names: &["/delete"],
        familiar: &[],
        permission: "souledit.delete",
        sender: SenderKind::Any,
        text: "general.version",
        params: &[Param {
            name: "count",
            shape: &Required(Whole(1_u8, 9)),
        }],
        run: |given, call| -> Answer {
            let count = given.next(&Required(Whole(1_u8, 9)))?;
            call.confirm(|| Message::text(format!("deletes {count}")))?;
            Ok(Outcome::reply(Message::text(format!("deleted {count}"))))
        },
    };

    #[test]
    fn faults_show_place_and_usage() {
        let server = Server::new("faults");
        assert_eq!(
            server.run(&DELETE, "x"),
            [
                "Not a whole number.",
                "//delete x ← here",
                "Usage: //delete <count>"
            ]
        );
    }

    #[test]
    fn a_command_waits_for_confirmation_once_and_not_forever() {
        let mut server = Server::new("confirm");
        assert_eq!(
            server.type_line("//confirm"),
            ["Nothing waits for confirmation."]
        );
        assert_eq!(server.run(&DELETE, "3")[0], "deletes 3");
        assert_eq!(server.type_line("//confirm"), ["deleted 3"]);
        assert_eq!(
            server.type_line("//confirm"),
            ["Nothing waits for confirmation."]
        );

        server.run(&DELETE, "4");
        server.now_ms += CONFIRM_MS + 1;
        assert_eq!(
            server.type_line("//confirm"),
            ["Nothing waits for confirmation."]
        );

        server.run(&DELETE, "5");
        server.denied.push("souledit.delete");
        assert_eq!(server.type_line("//confirm"), ["Unknown command."]);
    }

    #[test]
    fn command_blocks_need_the_setting() {
        let mut server = Server::new("command-blocks");
        server.sender = Sender::Block(0, [1, 2, 3]);
        assert_eq!(server.type_line("/souledit version").len(), 1);
        assert!(server.type_line("/souledit version")[0].contains("command-blocks"));
        server.configure("senders.command-blocks = true");
        // Permissions are not asked for.
        server.denied.push("souledit.version");
        assert!(server.type_line("/souledit version")[0].contains("1.2.3"));
        assert_eq!(
            server.type_line("/toggleplace"),
            ["Only players in the game can use this command."]
        );
    }

    #[test]
    fn nothing_runs_before_the_session_is_there() {
        let mut server = Server::new("loading");
        server.sender = Sender::Player(7);
        assert_eq!(server.type_line("//fast").len(), 1);
        assert!(!server.state.sessions.get(server.sender).is_ready());
    }
}
