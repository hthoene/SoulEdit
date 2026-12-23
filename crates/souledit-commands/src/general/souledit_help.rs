//! `/souledit help`: the same as `//help`.

use super::help;
use crate::Command;

pub const COMMAND: Command = Command {
    group: Some(&super::SOULEDIT),
    names: &["help"],
    ..help::COMMAND
};
