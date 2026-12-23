//! `//lay`: replaces the surface in the region.

use souledit_core::op::Cover;
use souledit_core::pattern::Pattern;
use soulkit::arguments;
use soulkit::command::Required;

use super::overlay::covering;
use crate::blocks::BlockPattern;
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        pattern: Box<dyn Pattern> = Required(BlockPattern),
    }
}

pub const COMMAND: Command = Command::with(&["/lay"], "souledit.region.lay", |given, call| {
    covering(call, Cover::Instead, Input::read(given)?.pattern)
})
.text("region.lay")
.takes(Input::PARAMS);
