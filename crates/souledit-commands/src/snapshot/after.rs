//! `/snapshot after`: chooses the snapshot for `/restore` that was made first after a date.

use souledit_core::snapshot::Choice;
use soulkit::arguments;
use soulkit::command::Required;
use soulkit::message::Message;

use super::looking::{choose, moment};
use super::{GROUP, Moment, RESTORE};
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        date: String = Required(Moment),
    }
}

pub const COMMAND: Command = Command::with(&["after"], RESTORE, |given, call| {
        let date = Input::read(given)?.date;
        let none = Message::new("snapshot.after.none").arg(date.as_str());
        choose(call, move |zone| Ok(Choice::After(moment(&date, zone)?)), none)
    })
.within(&GROUP)
.text("snapshot.after")
.takes(Input::PARAMS);
