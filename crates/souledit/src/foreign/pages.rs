//! The settings and the limits of groups as pages of a panel.

use std::sync::{Arc, Weak};

use souledit_commands::{State, limits, settings};
use soulkit::message::Message;
use soulkit_api::By;
use soulkit_api::panel::{Address, Block, Making, Mark, News, Noun};
use soulkit_server::panel::{Pages, Panel, Sections, Settings, Table, told};

use crate::server::Shared;

/// The names of the pages.
const SETTINGS: &str = "settings";
const LIMITS: &str = "limits";

/// The pages. `shared` is what will hold them.
pub fn pages(state: &Arc<State>, shared: &Weak<Shared>) -> Pages {
    panel(state, shared).pages()
}

fn panel(state: &Arc<State>, shared: &Weak<Shared>) -> Panel {
    let (then, words) = (Weak::clone(shared), Weak::clone(shared));
    let said = move |message: &Message| Some(words.upgrade()?.texts.for_panel(message));
    Panel::new("souledit")
        .then(move || {
            if let Some(shared) = then.upgrade() {
                shared.settings_changed();
            }
        })
        .words(move |message| said(message).unwrap_or_else(|| message.render(&|_| None)))
        .settings(grouped(
            Settings::new(SETTINGS, "Settings", state.current()).info(|info| {
                let help = "How SoulEdit works on this server, from its config.toml.";
                info.help = Some(help.to_owned());
            }),
        ))
        .table(groups(state))
}

/// Says that the files were read again.
pub fn read_again(pages: &Pages) {
    for page in [SETTINGS, LIMITS] {
        let mut news = News::new(page);
        news.by = Some(By::file());
        pages.changed(news);
    }
}

type Page = Settings<settings::Settings>;

/// Puts the sections of the file where people look for them.
fn grouped(page: Page) -> Page {
    page.group(
        "rules",
        "What players may do",
        [
            ("permissions", "Permissions"),
            ("limits.default", "Limits for everybody"),
            ("blocks", "Forbidden blocks"),
            ("protection", "Protected areas"),
            ("inventory", "Paying for blocks"),
            ("senders", "Command blocks"),
            ("api", "Other plugins and AI agents"),
        ],
    )
    .group(
        "editing",
        "How edits work",
        [
            ("confirm", "Questions before large edits"),
            ("fast", "Fast mode"),
            ("side-effects", "Side effects"),
            ("patterns", "Patterns"),
            ("chunks", "Chunks"),
            ("defaults", "What holds when nothing is typed"),
        ],
    )
    .group(
        "tools",
        "Tools and commands",
        [
            ("commands", "Names of commands"),
            ("wand", "Wand"),
            ("selection", "Selections"),
            ("trace", "Looking at blocks"),
            ("brush", "Brushes"),
            ("tools", "Tools"),
            ("superpickaxe", "Super pickaxe"),
            ("butcher", "Butcher"),
            ("navigation", "Moving around"),
            ("naturalize", "Naturalize"),
            ("plants", "Plants"),
            ("caves", "Caves"),
            ("ores", "Ores"),
        ],
    )
    .group(
        "files",
        "Files, backups and the web",
        [
            ("schematics", "Schematics"),
            ("web", "Loading from the web and sharing"),
            ("snapshots", "Backups of worlds"),
        ],
    )
    .group(
        "load",
        "Load of the server",
        [
            ("engine", "Time and memory for edits"),
            ("clipboard", "Clipboards"),
            ("session", "Sessions of players"),
        ],
    )
    .group(
        "looks",
        "What players see",
        [
            ("messages", "Messages"),
            ("colors", "Colours"),
            ("progress", "Progress of long edits"),
            ("outline", "Outline of the selection"),
            ("log", "Log of commands"),
        ],
    )
}

type Groups = Sections<settings::Settings, limits::Limits>;

/// The limits of groups, over those of everybody.
fn groups(state: &State) -> Table<Groups> {
    let base = "A player with the right souledit.limit.<name> has the limits of that group instead of those \
                for everybody, also stricter ones. With several groups the most generous value counts.";
    let mut everybody = Address::page(SETTINGS);
    everybody.block = Some("limits.default".to_owned());
    Sections::new(
        state.current(),
        |all| &all.limits.groups,
        |all| &mut all.limits.groups,
    )
    .names(|name| {
        limits::check_group(name).map_err(|_| told(&Message::new("page.group-name").arg(name)))
    })
    .help(|group| {
        let node = Message::typed(limits::node(group));
        told(&Message::new("page.group-of").arg(node))
    })
    .page(LIMITS, "Limits for groups", "everybody")
    .info(|info| info.help = Some(base.to_owned()))
    .noun(
        Noun::new("group", "groups"),
        "The limits for everybody hold.",
    )
    .making(
        Making::new(
            "Of a-z, 0-9, _ and -. Players of the group need the right souledit.limit.<name>, which \
             your plugin for rights gives.",
        )
        .title("Group"),
    )
    .columns(["max-changes", "max-volume", "max-brush-radius", "max-radius"])
    .block(Block::link("everybody", "Limits for everybody", everybody))
    .can_make(Mark::Careful)
    .can_remove("The limits for everybody hold for its players then. The right itself stays with them.")
}

#[cfg(test)]
mod tests {
    use souledit_commands::ClipboardRoom;
    use soulkit::testing::English;
    use soulkit_api::panel::testing::Trial;
    use soulkit_api::panel::{Asked, Asks, Owner as _, Person, Reader};

    use super::*;

    fn open(name: &str, text: &str) -> (Arc<State>, Pages) {
        let folder = soulkit::testing::folder(name);
        std::fs::write(folder.join("config.toml"), text).unwrap();
        let room = ClipboardRoom {
            memory: 1 << 20,
            file: 1 << 20,
        };
        let (state, _) = State::open(folder.clone(), folder, room);
        let state = Arc::new(state);
        let english = English::read(
            "souledit",
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../lang"),
        );
        let pages = panel(&state, &Weak::new())
            .words(move |message| english.text(message))
            .pages();
        (state, pages)
    }

    /// `UPDATE_PAGES=1` writes what the pages say of themselves into `lang/pages`.
    #[test]
    fn pages_have_their_texts() {
        let (_, pages) = open("panel-texts", "");
        pages.check_texts(concat!(env!("CARGO_MANIFEST_DIR"), "/../../lang/pages"));
    }

    /// `RECORD_PANEL=<folder>` writes down what is said, for the recorded messages of SoulKit.
    #[test]
    fn the_pages_keep_to_the_interface() {
        let text = "[limits.builder]\nmax-changes = 50000000\nmax-history-days = 30\n";
        let (state, pages) = open("panel-settings", text);
        let mut trial = Trial::new(&pages);
        if let Some(folder) = std::env::var_os("RECORD_PANEL") {
            trial = trial.write_down(folder, "souledit");
        }
        let tried = trial.run();
        assert_eq!((tried.pages, tried.values, tried.objects), (2, 2, 1));
        assert_eq!(state.settings().limits.count(), 1);
    }

    #[test]
    fn every_setting_is_in_a_group_and_no_secret_is_shown() {
        let secret = "web.destinations = { site = 'https://example.com/meow' }";
        let (_, pages) = open("panel-groups", secret);
        let send = |function: &str, request| Ok(pages.answer(function, &request));
        let reader = Reader::new(send, Asked::by(Person::new(Asks::Console)));
        let page = reader.page(SETTINGS).unwrap();
        let ids: Vec<_> = page
            .blocks
            .iter()
            .map(|block| block.id().to_owned())
            .collect();
        assert!(ids.iter().all(|id| id.starts_with("group-")), "{ids:?}");
        let values = reader.read_all(SETTINGS, None).unwrap();
        assert!(!format!("{page:?}{values:?}").contains("meow"));
        assert_eq!(values.values["web.destinations"].set, Some(true));
    }
}
