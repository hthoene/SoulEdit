//! Texts for players and the console. The server has the language files and shows each player
//! their language. Every text goes through here, so this is the place where placeholders of other
//! plugins will be filled in.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::sync::{Mutex, PoisonError};

use souledit_commands::common::config::Problem;
use souledit_commands::common::message::{Click, Content, Message, Tone};
use souledit_commands::common::overrides::{self, Overrides};
use soulshale_plugin::{ClickEvent, TextColor};
use soulshale_plugin::{Component, Result, Text, translations};

/// The language of the console and of players whose language has no texts.
const LOCALE: &str = "en_us";

/// The texts of a plugin.
#[derive(Debug)]
pub struct Texts {
    /// What stands before the keys in the language files.
    plugin: &'static str,
    /// The texts of the package that an admin has changed, by language and key.
    originals: Mutex<BTreeMap<(String, String), String>>,
}

impl Texts {
    /// The texts of the plugin with this id.
    pub const fn new(plugin: &'static str) -> Self {
        Self {
            plugin,
            originals: Mutex::new(BTreeMap::new()),
        }
    }

    /// The message as the server takes it for a player.
    pub fn text(&self, message: Message) -> Text {
        self.component(message).into()
    }

    fn component(&self, message: Message) -> Component {
        let mut component = match message.content {
            Content::Text(text) => Component::text(text),
            Content::Key(key, args) => Component::translatable(format!("{}.{key}", self.plugin))
                .args(args.into_iter().map(|arg| self.component(arg))),
            Content::Parts(parts) => {
                Component::empty().children(parts.into_iter().map(|part| self.component(part)))
            }
        };
        component = match message.tone {
            Tone::Plain => component,
            Tone::Error => component.color(TextColor::RED),
            Tone::Marked => component.color(TextColor::RED).underlined(),
            Tone::Quiet => component.color(TextColor::GRAY),
            Tone::Accent => component.color(TextColor::AQUA),
        };
        match message.click {
            None => component,
            Some(Click::Run(command)) => component.click(ClickEvent::RunCommand(command)),
            Some(Click::Suggest(command)) => component.click(ClickEvent::SuggestCommand(command)),
            Some(Click::Copy(text)) => component.click(ClickEvent::CopyToClipboard(text)),
        }
    }

    /// The message for the console and the log.
    pub fn plain(&self, message: &Message) -> String {
        message.render(&|key| translations::pattern(&format!("{}.{key}", self.plugin), LOCALE).ok())
    }

    /// Replaces texts by those of an admin; earlier changes that are gone are taken back.
    /// Answers with the texts that do not exist.
    pub fn change(&self, changed: &Overrides) -> Result<Vec<Problem>> {
        let mut problems = Vec::new();
        let mut originals = self
            .originals
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut texts: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
        originals.retain(|(locale, key), original| {
            let still = changed.get(locale).is_some_and(|c| c.contains_key(key));
            if !still {
                let texts = texts.entry(locale.clone()).or_default();
                texts.insert(key.clone(), std::mem::take(original));
            }
            still
        });
        for (locale, changed) in changed {
            for (key, text) in changed {
                if let Entry::Vacant(entry) = originals.entry((locale.clone(), key.clone())) {
                    let own = key
                        .strip_prefix(self.plugin)
                        .is_some_and(|key| key.starts_with('.'));
                    match translations::pattern(key, locale) {
                        Ok(original) if own => entry.insert(original),
                        _ => {
                            problems.push(overrides::unknown(locale, key));
                            continue;
                        }
                    };
                }
                let texts = texts.entry(locale.clone()).or_default();
                texts.insert(key.clone(), text.clone());
            }
        }
        for (locale, texts) in texts {
            translations::register(&locale, &overrides::json(&texts))?;
        }
        Ok(problems)
    }
}
