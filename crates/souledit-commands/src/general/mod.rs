//! Commands about the plugin itself and about the session.

mod listing;

use soulkit::area;

use crate::{Command, Group};

area! { Command:
    cancel, confirm, cui, fast, gmask, gsmask, gtransform, help, limit, limits, masks, patterns, perf, placement, registry, reload, report, searchitem, souledit_help, status,
    takeback, toggleplace, transforms, tz, version, wea, world,
}

pub use perf::{SIDE_EFFECTS, SideEffect};

/// `/souledit …`
static SOULEDIT: Group = Group::new(&["souledit", "se"]);
