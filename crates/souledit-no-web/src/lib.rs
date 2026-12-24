//! Stands in for `souledit-web` in the WASM build, whose sandbox has no connections and no threads
//! to wait for them. So nothing of that code is in it.

#![forbid(unsafe_code)]

use std::sync::Arc;

use souledit_commands::web::Web;

/// Nobody who talks to the web.
pub fn web(_log: fn(&str)) -> Option<Arc<dyn Web>> {
    None
}
