//! What players and the console type: registers every command, carries out its answer and
//! suggests how a line can go on.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use souledit_commands::session::Sender;
use souledit_commands::{
    Command, Group, Handler, Outcome, Root, commands, run, run_group, suggest,
};
use soulshale_plugin::prelude::*;
use soulshale_plugin::{Command as Node, Concurrent, Invocation, event, raw, scheduler};

use crate::common::exec;
use crate::players;
use crate::plugin::SoulEdit;
use crate::server::{Server, block};

type CommandNode = Node<SoulEdit, Concurrent>;

/// The first words we answer to, without the slash the player types.
pub type Roots = BTreeMap<String, Root<Handler>>;

/// The name of the one argument the server knows: everything behind the command.
const LINE: &str = "arguments";

/// Registers permissions, commands and suggestions. The server skips names another plugin has.
pub fn register(load: &mut Load<SoulEdit, Concurrent>, roots: &Roots) -> Result<()> {
    let permissions: BTreeSet<_> = commands().map(|command| command.permission).collect();
    for node in permissions {
        load.permission(node, PermissionDefault::Op)?;
    }
    for (name, root) in roots {
        load.command(match root {
            Root::Command(command) => node(name, command),
            Root::Group(group, commands) => group_node(name, group, commands),
        })?;
    }
    if exec::SUGGEST_BY_EVENT {
        load.on::<event::TabComplete>().handle(|plugin, _, event| {
            complete(plugin, event);
            Ok(())
        })?;
    }
    Ok(())
}

/// Leaves only the names we were given, so that we do not answer for another plugin. They are
/// told apart by their permission.
pub fn keep_ours(roots: &mut Roots) -> Result<()> {
    let names = raw::strings(|text| {
        raw::commands::server_commands(&mut |command| {
            text(&command.name);
            text(&command.permission);
        })
    })?;
    let (names, _) = names.as_chunks();
    let permissions: BTreeMap<_, _> = names.iter().map(|[name, node]| (name, node)).collect();
    roots.retain(|name, root| {
        let ours = match root {
            Root::Command(command) => command.permission,
            Root::Group(..) => "",
        };
        permissions.get(name).is_some_and(|given| *given == ours)
    });
    Ok(())
}

fn group_node(name: &str, group: &'static Group, commands: &[&'static Command]) -> CommandNode {
    let root = CommandNode::literal(name).executes(move |plugin, _, invocation| {
        let server = plugin.server(sender(invocation.sender()));
        carry_out(&server, run_group(group, &server))?;
        Ok(1)
    });
    commands.iter().fold(root, |root, command| {
        let nodes = command.names.iter().map(|name| node(name, command));
        nodes.fold(root, Node::then)
    })
}

fn node(name: &str, command: &'static Command) -> CommandNode {
    let line = CommandNode::argument(LINE, ArgType::GreedyString)
        .executes(move |plugin, _, invocation| {
            execute(
                plugin,
                command,
                invocation.string(LINE).unwrap_or_default(),
                invocation,
            )
        })
        .suggests(move |plugin, _, request| {
            let sender = sender(request.sender());
            if exec::SUGGEST_BY_EVENT && matches!(sender, Sender::Player(_)) {
                return Ok(Vec::new());
            }
            // The server puts these in place of all arguments, so they begin with those typed.
            let line = request.remaining();
            let found = suggest(command, line, &plugin.server(sender));
            let typed = &line[..found.start];
            let texts = found.texts.iter().map(|text| format!("{typed}{text}"));
            Ok(texts.collect())
        });
    CommandNode::literal(name)
        .requires(command.permission)
        .executes(move |plugin, _, invocation| execute(plugin, command, "", invocation))
        .then(line)
}

fn sender(sender: soulshale_plugin::Sender) -> Sender {
    use soulshale_plugin::Sender as Raw;
    match sender {
        Raw::Console => Sender::Console,
        Raw::Player(uuid) => Sender::Player(uuid.to_u128()),
        Raw::CommandBlock(world, at) => {
            let at = block(at);
            let world = u64::from(world.index) << 32 | u64::from(world.generation);
            Sender::Block(world, [at.x, at.y, at.z])
        }
        Raw::Entity(uuid) => Sender::Entity(uuid.to_u128()),
    }
}

fn execute(
    plugin: &SoulEdit,
    command: &'static Command,
    line: &str,
    invocation: &Invocation<'_>,
) -> Result<i32> {
    let server = plugin.server(sender(invocation.sender()));
    let state = &plugin.shared.state;
    let outcome = run(command, line, server.sender, state, &server);
    carry_out(&server, outcome)?;
    players::save_later(&plugin.shared, state.sessions.get(server.sender))?;
    Ok(1)
}

fn carry_out(server: &Server, outcome: Outcome) -> Result<()> {
    match outcome {
        Outcome::Reply(lines) => server.send(lines),
        Outcome::Edit(edit) => server.start(edit),
        Outcome::Later(job) => {
            let server = server.clone();
            scheduler::run_async(move || {
                let lines = job(&server);
                server.send(lines);
            })?;
        }
    }
    Ok(())
}

fn find(plugin: &SoulEdit, first: &str, rest: &str) -> Option<(&'static Command, usize)> {
    plugin.roots.get()?.get(first)?.command(rest)
}

/// Suggests how a line with one of our commands can go on. The server calls this off the tick.
fn complete(plugin: &SoulEdit, event: &mut event::TabCompleteEvent<'_>) {
    let line = event.line();
    let Some((first, rest)) = line.strip_prefix('/').and_then(|line| line.split_once(' ')) else {
        return;
    };
    let Some((command, start)) = find(plugin, first, rest) else {
        return;
    };
    let server = plugin.server(Sender::Player(event.player().to_u128()));
    let found = suggest(command, &rest[start..], &server);
    let start = line.len() - rest.len() + start + found.start;
    if let (false, Ok(start)) = (found.texts.is_empty(), u32::try_from(start)) {
        event.set_start(start);
        event.set_suggestions(&Text::json(found.json()));
    }
}

impl SoulEdit {
    fn server(&self, sender: Sender) -> Server {
        Server::new(Arc::clone(&self.shared), sender)
    }
}
