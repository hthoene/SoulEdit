//! Commands about the plugin itself.

use crate::common::area::area;
use crate::common::spec::Group;

area! { version }

/// `/souledit …`
static SOULEDIT: Group = Group {
    names: &["souledit", "se"],
};
