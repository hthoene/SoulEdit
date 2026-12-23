//! Helpers for the tests of commands: a server, and texts as a player sees them. The tests of
//! the lists are here too; they cover every command by themselves.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::{AREAS, About, Handler, Host, Outcome, commands};

/// A server with fixed answers.
pub struct TestHost;

impl Host for TestHost {
    fn about(&self) -> About {
        About {
            version: "1.2.3",
            format: "native",
            server: "Soulshale 0.1.0 for Minecraft 26.4.1".to_owned(),
        }
    }
}

/// Runs a command and returns its reply in English. Fails when the text is missing or takes
/// another number of arguments.
pub fn reply(run: Handler, host: &dyn Host) -> String {
    let Outcome::Reply(message) = run(host);
    let area = message.key.split('.').nth(1).unwrap();
    let text = &texts(area, "en_us")[message.key];
    assert_eq!(text.matches("%s").count(), message.args.len(), "{text}");
    message
        .args
        .iter()
        .fold(text.clone(), |text, arg| text.replacen("%s", arg, 1))
}

fn texts(area: &str, locale: &str) -> BTreeMap<String, String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../lang")
        .join(area)
        .join(locale)
        .with_extension("json");
    let json = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&json).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

#[test]
fn every_text_exists_in_english_and_german_with_the_same_arguments() {
    for (area, _) in AREAS {
        let shape = |locale| -> BTreeMap<String, usize> {
            let texts = texts(area, locale).into_iter();
            texts
                .map(|(key, text)| (key, text.matches('%').count()))
                .collect()
        };
        let english = shape("en_us");
        assert_eq!(english, shape("de"), "{area}");
        let prefix = format!("souledit.{area}.");
        assert!(english.keys().all(|key| key.starts_with(&prefix)), "{area}");
    }
}

#[test]
fn names_of_commands_are_unique() {
    let mut seen = BTreeSet::new();
    for command in commands() {
        assert_ne!(command.names, [""; 0]);
        for name in command.names {
            let group = command.group.map(|group| group.names[0]);
            assert!(seen.insert((group, *name)), "{name} is taken");
        }
    }
}

#[test]
fn permissions_follow_the_scheme() {
    for command in commands() {
        let node = command.permission;
        let words = node.strip_prefix("souledit.").unwrap_or_default();
        let valid = |c: char| c.is_ascii_lowercase() || c == '-';
        assert!(
            words
                .split('.')
                .all(|word| !word.is_empty() && word.chars().all(valid)),
            "{node}"
        );
    }
}
