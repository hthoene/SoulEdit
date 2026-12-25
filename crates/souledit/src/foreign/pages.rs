//! The settings as a page of a panel.

use std::sync::{Arc, Weak};

use souledit_commands::State;
use soulkit_server::panel::{Pages, Panel, Settings};

use crate::server::Shared;

/// The page with the settings. `shared` is what will hold it.
pub fn pages(state: &Arc<State>, shared: Weak<Shared>) -> Pages {
    let words = Weak::clone(&shared);
    let page = Settings::new("settings", "Settings", state.current())
        .then(move || {
            shared
                .upgrade()
                .iter()
                .for_each(|shared| shared.settings_changed())
        })
        .words(move |message| match words.upgrade() {
            Some(shared) => shared.texts.plain(message),
            None => String::new(),
        });
    Panel::new("souledit").settings(page).pages()
}

#[cfg(test)]
mod tests {
    use souledit_commands::ClipboardRoom;
    use soulkit_api::panel::testing::Trial;

    use super::*;

    #[test]
    fn the_settings_are_a_page_that_keeps_to_the_interface() {
        let folder = soulkit::testing::folder("panel-settings");
        let room = ClipboardRoom {
            memory: 1 << 20,
            file: 1 << 20,
        };
        let (state, problems) = State::open(folder.clone(), folder, room);
        assert!(problems.is_empty());
        let state = Arc::new(state);
        let tried = Trial::new(&pages(&state, Weak::new())).run();
        assert_eq!((tried.pages, tried.values), (1, 1));
    }
}
