//! Commands about the plugin itself and about the session.

use soulkit::area;

use crate::{Command, Group};

area! { Command:
    cancel, confirm, fast, help, limit, limits, perf, placement, reload, searchitem, souledit_help, status,
    toggleplace, version, world,
}

/// `/souledit …`
static SOULEDIT: Group = Group::new(&["souledit", "se"]).familiar(&["worldedit", "we", "fawe"]);
