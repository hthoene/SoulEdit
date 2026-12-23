//! Commands about the plugin itself and about the session.

use crate::common::spec::{Group, area};

area! {
    cancel, confirm, fast, help, limit, perf, placement, reload, searchitem, souledit_help, status,
    toggleplace, version, world,
}

pub use help::group_overview;

/// `/souledit …`
static SOULEDIT: Group = Group {
    names: &["souledit", "se"],
    familiar: &["worldedit", "we", "fawe"],
};
