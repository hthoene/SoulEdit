//! `/brush command`: runs commands at the target, as the player.

use souledit_core::common::pos::{BlockBox, BlockPos};
use soulkit::arguments;
use soulkit::command::Required;
use soulkit::command::kind::{CommandLine, SIZE};
use soulkit::message::Message;

use super::shape::RADIUS;
use super::{Brush, Stroked, binds, checked_size, whole};
use crate::{Call, CommandsAt, Failure, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        radius: f64 = Required(SIZE),
        commands: String = Required(CommandLine),
    }
}

/// The commands of a line at each of some blocks, with what the placeholders stand for.
pub fn at_each(
    call: &Call<'_>,
    (world, points): (&str, &[BlockPos]),
    radius: f64,
    commands: &str,
) -> Result<Stroked, Failure> {
    let commands = commands.split(';').map(str::trim);
    // One slash is what players type in front of every command.
    let commands = commands.map(|line| line.strip_prefix('/').unwrap_or(line));
    let commands: Vec<_> = commands.filter(|line| !line.is_empty()).collect();
    if commands.is_empty() {
        return Err(Message::new("brush.command.none").into());
    }
    let most = call.settings.brush.max_commands;
    if commands.len().saturating_mul(points.len()) > most as usize {
        return Err(Message::new("brush.command.too-many").arg(most).into());
    }
    let commands = points.iter().map(|&at| {
        let filled = |line: &&str| {
            line.replace("{x}", &at.x.to_string())
                .replace("{y}", &at.y.to_string())
                .replace("{z}", &at.z.to_string())
                .replace("{world}", world)
                .replace("{size}", &radius.to_string())
        };
        CommandsAt {
            world: world.to_owned(),
            area: BlockBox::new(at, at).grown(whole(radius)),
            lines: commands.iter().map(filled).collect(),
        }
    });
    Ok(Stroked {
        commands: commands.collect(),
        ..Stroked::default()
    })
}

pub const BRUSH: Brush = Brush::new(
    binds(&["command", "cmd"], "souledit.brush.command", "brush.command", Input::PARAMS),
    |given, call, target| {
        let input = Input::read(given)?;
        let radius = checked_size(call, input.radius, RADIUS)?;
        at_each(call, (&target.world, &[target.at]), radius, &input.commands)
    },
);
