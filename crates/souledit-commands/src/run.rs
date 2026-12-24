//! Runs commands: checks the sender, reads the line, turns failures into messages.

use std::cell::{Cell, OnceCell, RefCell};
use std::sync::Arc;

use souledit_core::common::context::{BlockContent, Captured, Context, Held, NoBlock};
use souledit_core::common::pos::BlockPos;
use souledit_core::op::NamedBuilds;
use soulkit::command::caller::OnlinePlayer;
use soulkit::command::spec::SenderKind;
use soulkit::command::{self, Caller, Sender};
use soulkit::message::{Click, Message, Tone};

use crate::brush::Drawn;
use crate::clipboard::first;
use crate::limits::{Limit, Limits};
use crate::session::{Clipboards, Slot, Waiting};
use crate::settings::Settings;
use crate::{Answer, Command, Failure, Hand, Host, Next, Outcome, Reader, Shelf, SoulEdit, State};

/// Takes what a task has found, see [`Call::later`].
pub type Then<T> = Box<dyn FnOnce(T) -> Next + Send>;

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
    /// Filled when first asked for: each group is a question to the server.
    limits: OnceCell<Limits>,
    confirmed: bool,
    /// Whether it needs one certain clipboard, the first one.
    takes_first: Cell<bool>,
    /// The block that was clicked, for a click.
    clicked: Cell<Option<BlockPos>>,
    /// The clipboards of the brush or tool that is used.
    bound: RefCell<Option<Clipboards>>,
    /// The builds from web addresses that are still to be fetched for its edit.
    pub(crate) missing: RefCell<Vec<Arc<NamedBuilds>>>,
    /// What another plugin has answered for this click with its brush.
    drawn: RefCell<Option<Drawn>>,
}

impl std::fmt::Debug for Call<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Call")
            .field("sender", &self.sender)
            .field("command", &self.command.names)
            .finish_non_exhaustive()
    }
}

impl<'a> Call<'a> {
    /// Collects what a command works with, for a sender who may run it.
    pub(crate) fn new(
        command: &'static Command,
        line: &'a str,
        sender: Sender,
        state: &'a Arc<State>,
        host: &'a dyn Host,
    ) -> Result<Self, Failure> {
        let session = state.sessions.get(sender);
        if !session.is_ready() {
            return Err(Message::new("common.session-loading").into());
        }
        Ok(Self {
            host,
            sender,
            state,
            settings: state.settings(),
            session,
            command,
            line,
            limits: OnceCell::new(),
            confirmed: false,
            takes_first: Cell::new(false),
            clicked: Cell::new(None),
            bound: RefCell::default(),
            missing: RefCell::default(),
            drawn: RefCell::default(),
        })
    }

    /// The same for another command, whose permission the caller has asked for.
    pub(crate) fn running<'b>(&'b self, command: &'static Command, line: &'b str) -> Call<'b> {
        Call {
            command,
            line,
            ..self.clone()
        }
    }

    /// The limits of the sender's groups.
    pub fn limits(&self) -> Limits {
        let read = || self.settings.limits.of(|node| self.host.may(node));
        *self.limits.get_or_init(read)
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
    pub fn whose(&self, named: Option<OnlinePlayer>, permission: &str) -> Result<Sender, Message> {
        match named {
            None => Ok(self.sender),
            Some(player) if self.host.may(permission) => Ok(Sender::Player(player.id)),
            Some(_) => Err(Message::new("common.not-others")),
        }
    }

    /// What the patterns and masks of the command refer to.
    pub fn context(&self) -> Result<&Context, Message> {
        context_of(self.host)
    }

    /// Reads the blocks a text names by their places, such as `hand` or `pos1`, before a pattern or
    /// mask in it is read. Asks the server for nothing else.
    pub fn look_up(&self, text: &str) -> Result<(), Message> {
        for held in Held::named_in(text) {
            let blocks = &self.context()?.captured.blocks;
            blocks.look_up(held, || self.held_block(held));
        }
        Ok(())
    }

    pub(crate) fn held_block(&self, held: Held) -> Result<BlockContent, NoBlock> {
        match held {
            Held::Hand => self.host.item_block(Hand::Main.slot()),
            Held::OffHand => self.host.item_block(Hand::Off.slot()),
            Held::Slot(slot) => self.host.item_block(&format!("hotbar.{}", slot - 1)),
            Held::FirstPosition => {
                let world = self.world().map_err(|_| NoBlock::Empty)?;
                let first = self
                    .session
                    .with(|session| session.selections.first(&world));
                let at = first.ok_or(NoBlock::Empty)?;
                self.host.block_in(&world, at).ok_or(NoBlock::OutOfReach)
            }
        }
    }

    /// What a text of a brush or tool refers to: what was `kept` when it was given or, after a
    /// restart of the server, what is there now.
    pub fn captured(&self, kept: Option<&Captured>, text: &str) -> Result<Captured, Message> {
        if let Some(kept) = kept {
            return Ok(kept.clone());
        }
        self.look_up(text)?;
        Ok(self.context()?.captured.clone())
    }

    /// The schematics as the sender sees them.
    pub fn shelf(&self) -> Shelf {
        self.state.shelf(self.sender, |node| self.host.may(node))
    }

    /// Lets a command go on only after `//confirm`. `why` says what is about to happen.
    pub fn confirm(&self, why: impl FnOnce() -> Message) -> Result<(), Failure> {
        if self.confirmed {
            Ok(())
        } else {
            Err(Failure::Confirm {
                why: why(),
                seconds: self.settings.confirm.seconds,
            })
        }
    }

    /// The same for a command that only knows in the background what is about to happen. `None` if
    /// it was confirmed.
    pub fn asking(&self) -> Option<Asking> {
        (!self.confirmed).then(|| Asking {
            session: Arc::clone(&self.session),
            command: self.command,
            line: self.line.to_owned(),
            seconds: self.settings.confirm.seconds,
        })
    }

    /// Goes on with the command after a task that has found a `T`, with the settings and limits of
    /// that moment.
    pub fn later<T: Send + 'static>(
        &self,
        go_on: impl FnOnce(&Call<'_>, T) -> Answer + Send + 'static,
    ) -> Then<T> {
        let (state, sender) = (Arc::clone(self.state), self.sender);
        let (command, line) = (self.command, self.line.to_owned());
        let confirmed = self.confirmed;
        Box::new(move |found| {
            Box::new(move |host| {
                let call = Call::new(command, &line, sender, &state, host);
                let answer = call.and_then(|mut call| {
                    call.confirmed = confirmed;
                    let answer = go_on(&call, found);
                    call.may_ask(answer.and_then(|outcome| call.once_fetched(outcome)))
                });
                answer.unwrap_or_else(|failure| explain(command, &line, failure, host))
            })
        })
    }

    /// Lets the command wait for `//confirm` if that is its answer.
    fn may_ask(&self, answer: Answer) -> Answer {
        if matches!(answer, Err(Failure::Confirm { .. }))
            && let Some(asking) = self.asking()
        {
            asking.wait(self.host.now_ms());
        }
        answer
    }

    /// Notes that the command works with the first clipboard, whatever others there are. The sender
    /// is told so.
    pub fn takes_first(&self) {
        self.takes_first.set(true);
    }

    /// Notes the block a click means. The transform of the session turns and scales around it.
    pub(crate) fn clicks(&self, at: BlockPos) {
        self.clicked.set(Some(at));
    }

    /// Notes the clipboards that a brush or tool was bound with, if it keeps some.
    pub(crate) fn uses(&self, bound: Option<Clipboards>) {
        self.bound.replace(bound);
    }

    /// The clipboards of the brush or tool that is used, or those of the session.
    pub(crate) fn clipboards(&self) -> Option<Clipboards> {
        let bound = self.bound.borrow().clone();
        bound.or_else(|| self.session.with(|session| session.clipboards().cloned()))
    }

    /// Notes what a plugin has answered for this click.
    pub(crate) fn draws(&self, drawn: Drawn) {
        self.drawn.replace(Some(drawn));
    }

    /// Takes it, if there is an answer.
    pub(crate) fn drawn(&self) -> Option<Drawn> {
        self.drawn.take()
    }

    /// That block.
    pub(crate) fn clicked(&self) -> Option<BlockPos> {
        self.clicked.get()
    }
}

/// Lets a command wait for `//confirm`.
#[derive(Debug)]
pub struct Asking {
    session: Arc<Slot>,
    command: &'static Command,
    line: String,
    seconds: u32,
}

impl Asking {
    /// The command waits from now on. `why` says what is about to happen; the answer is for the
    /// sender.
    pub fn ask(self, why: Message, now_ms: u64) -> Vec<Message> {
        let seconds = self.seconds;
        self.wait(now_ms);
        asks(why, seconds)
    }

    fn wait(self, now_ms: u64) {
        let waiting = Waiting {
            command: self.command,
            line: self.line,
            until_ms: now_ms.saturating_add(u64::from(self.seconds) * 1_000),
        };
        self.session
            .change(|session| session.waiting = Some(waiting));
    }
}

/// What somebody is told whose command waits for `//confirm`.
fn asks(why: Message, seconds: u32) -> Vec<Message> {
    let click = Message::text("//confirm")
        .tone(Tone::Command)
        .click(Click::Run("//confirm".to_owned()));
    vec![
        why.tone(Tone::Error),
        Message::new("common.confirm").arg(click).arg(seconds),
    ]
}

/// What the patterns and masks of a caller refer to.
pub fn context_of(caller: &dyn Caller<SoulEdit>) -> Result<&Context, Message> {
    let context = caller.own().context.as_ref();
    context.ok_or_else(|| Message::new("common.starting"))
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
                Err(failure) => explain(command, &line, failure, host),
            }
        }
        Err(failure) => explain(command, line, failure, host),
    }
}

/// Checks whether the sender may run a command and collects what it works with.
pub(crate) fn prepare<'a>(
    command: &'static Command,
    line: &'a str,
    sender: Sender,
    state: &'a Arc<State>,
    host: &'a dyn Host,
) -> Result<Call<'a>, Failure> {
    let settings = state.settings();
    match sender {
        _ if settings.permissions.is_off(command.permission) => {
            return Err(Message::new("common.unknown-command").into());
        }
        Sender::Console | Sender::Player(_)
            if !command.asks_itself && !host.may(command.permission) =>
        {
            return Err(Message::new("common.unknown-command").into());
        }
        Sender::Block(..) | Sender::Entity(_) if !settings.senders.command_blocks => {
            return Err(Message::new("common.no-command-blocks").into());
        }
        _ => {}
    }
    if command.sender == SenderKind::Player && !matches!(sender, Sender::Player(_)) {
        return Err(Message::new("common.players-only").into());
    }
    Call::new(command, line, sender, state, host)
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
    call.look_up(line)?;
    let mut reader = Reader::new(command.params, line, host)?;
    let answer = (command.run)(&mut reader, &call);
    let answer = call.may_ask(answer.and_then(|outcome| call.once_fetched(outcome)));
    let takes_first = call.takes_first.get() || first::names_clipboard(line);
    answer.map(|outcome| {
        if takes_first {
            first::mention(&call, outcome)
        } else {
            outcome
        }
    })
}

pub(crate) fn explain(command: &Command, line: &str, failure: Failure, host: &dyn Host) -> Outcome {
    let lines = match failure {
        Failure::Wrong(failure) => command::run::explain_to(command, line, &failure, host),
        Failure::Confirm { why, seconds } => asks(why, seconds),
        // Only `//confirm` says so, and what it has confirmed is never `//confirm`.
        Failure::Confirmed(..) => Vec::new(),
    };
    Outcome::Reply(lines)
}

#[cfg(test)]
mod tests {
    use soulkit::command::Required;
    use soulkit::command::kind::Whole;

    use crate::testing::Server;
    use crate::{Command, Outcome, Param};

    use super::*;

    static DELETE: Command = Command::with(&["/delete"], "souledit.delete", |given, call| {
        let count = given.next(&Required(Whole(1_u8, 9)))?;
        call.confirm(|| Message::text(format!("deletes {count}")))?;
        Ok(Outcome::reply(Message::text(format!("deleted {count}"))))
    })
    .text("general.version")
    .takes(&[Param {
        name: "count",
        shape: &Required(Whole(1_u8, 9)),
    }]);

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
        server.now_ms += 30_001;
        assert_eq!(
            server.type_line("//confirm"),
            ["Nothing waits for confirmation."]
        );

        server.run(&DELETE, "5");
        server.denied.push("souledit.delete");
        assert_eq!(server.type_line("//confirm"), ["Unknown command."]);
    }

    #[test]
    fn a_permission_can_be_taken_from_everybody() {
        let mut server = Server::new("permissions-off");
        assert_ne!(server.type_line("//size"), ["Unknown command."]);
        server.configure(
            "permissions.off = ['souledit.selection.*', 'souledit.version']\n\
             senders.command-blocks = true",
        );
        assert_eq!(server.type_line("//size"), ["Unknown command."]);
        let version = server.type_line("//help /souledit version");
        assert_eq!(version, ["Unknown command."]);
        server.sender = Sender::Block(0, [1, 2, 3]);
        assert_eq!(server.type_line("/souledit version"), ["Unknown command."]);
        server.sender = Sender::Player(1);
        server.write(
            "config.toml",
            "permissions.off = ['souledit.*x', 'worldedit.wand']",
        );
        assert_eq!(server.type_line("/souledit reload").len(), 2);
    }

    #[test]
    fn some_blocks_and_their_data_need_a_permission() {
        let is_edited = |denied: &'static str, pattern: &str| {
            let mut server = Server::new("disallowed");
            server.configure("blocks.disallowed = ['dirt']");
            server.denied.push(denied);
            server.type_line(&format!("//sphere {pattern} 1"));
            !server.edits.take().is_empty()
        };
        let (any_block, data) = ("souledit.anyblock", "souledit.nbt");
        assert!(is_edited(data, "dirt") && is_edited(any_block, "stone"));
        assert!(!is_edited(any_block, "dirt") && !is_edited(any_block, "5%stone,dirt"));
        assert!(is_edited(any_block, "chest{a:1}") && !is_edited(data, "chest{a:1}"));
    }

    #[test]
    fn a_large_edit_asks_if_the_settings_say_so() {
        let server = Server::new("confirm-blocks");
        server.configure("confirm = { blocks = 200, seconds = 7 }");
        server.type_line("//sphere stone 2");
        assert_eq!(server.edits.borrow().len(), 1);
        let told = server.type_line("//sphere stone 5");
        assert!(
            told[0].contains("1,331") && told[1].contains('7'),
            "{told:?}"
        );
        assert_eq!(server.edits.borrow().len(), 1);
        server.type_line("//confirm");
        assert_eq!(server.edits.borrow().len(), 2);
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
