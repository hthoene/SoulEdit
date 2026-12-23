//! What players and the console type: registers every command and carries out its answer.

use std::collections::{BTreeMap, BTreeSet};

use souledit_commands::{Handler, Outcome, commands};
use soulshale_plugin::prelude::*;
use soulshale_plugin::{Concurrent, Invocation};

use crate::common::texts;
use crate::plugin::SoulEdit;

type Node = Command<SoulEdit, Concurrent>;

/// Registers all commands and their permissions.
pub fn register(load: &mut Load<SoulEdit, Concurrent>) -> Result<()> {
    let permissions: BTreeSet<_> = commands().map(|command| command.permission).collect();
    for node in permissions {
        load.permission(node, PermissionDefault::Op)?;
    }
    let mut groups = BTreeMap::new();
    for command in commands() {
        for name in command.names {
            let node = || {
                let run = command.run;
                Node::literal(name)
                    .requires(command.permission)
                    .executes(move |plugin, _, invocation| execute(plugin, run, invocation))
            };
            let Some(group) = command.group else {
                load.command(node())?;
                continue;
            };
            for first in group.names {
                let root = groups.remove(first).unwrap_or_else(|| Node::literal(first));
                groups.insert(first, root.then(node()));
            }
        }
    }
    groups.into_values().try_for_each(|root| load.command(root))
}

fn execute(plugin: &SoulEdit, run: Handler, invocation: &Invocation<'_>) -> Result<i32> {
    match run(plugin) {
        Outcome::Reply(message) => invocation.reply(&texts::text(message))?,
    }
    Ok(1)
}
