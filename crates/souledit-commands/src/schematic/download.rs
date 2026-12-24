//! `/download`: the clipboard as a file, through the first place of `/schem share`.

use soulkit::arguments;
use soulkit::command::Preset;

use super::FormatName;
use super::share::share;
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        format: String = Preset(FormatName, "sponge.3", "download-format", "The format of the files that /download sends."),
    }
}

pub const COMMAND: Command = Command::with(&["download"], "souledit.clipboard.download", |given, call| {
        share(call, None, None, &Input::read(given)?.format)
    })
.text("schematic.download")
.takes(Input::PARAMS);
