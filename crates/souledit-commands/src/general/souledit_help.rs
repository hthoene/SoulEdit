//! `/souledit help`: the same as `//help`.

use super::help;
use crate::Command;

pub const COMMAND: Command = {
    let mut command = help::COMMAND;
    command.names = &["help"];
    command.within(&super::SOULEDIT)
};
