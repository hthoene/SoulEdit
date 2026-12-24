//! Commands about the plugin itself and about the session.

mod listing;

use soulkit::area;

use crate::{Command, Group};

area! { Command:
    cancel, confirm, fast, gmask, gsmask, gtransform, help, limit, limits, masks, patterns, perf, placement, reload, searchitem, souledit_help, status,
    toggleplace, transforms, tz, version, wea, world,
}

/// `/souledit …`
static SOULEDIT: Group = Group::new(&["souledit", "se"]).familiar(&["worldedit", "we", "fawe"]);
