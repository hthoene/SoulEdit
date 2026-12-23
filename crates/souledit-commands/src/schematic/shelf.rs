//! The files somebody may reach, and where they are.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use souledit_core::format::Format;
use soulkit::message::{Message, Tone};

use super::name::{SchematicName, candidates, format_of};
use super::owners::Known;
use super::{CHANGE_OTHERS, SEE_OTHERS, failed};
use crate::session::{Sender, uuid};
use crate::settings;

/// Entries of a folder that are looked at for suggestions.
const MOST_LOOKED_AT: usize = 1_000;

/// The schematics as one sender sees them. A *key* is the path of a file below the folder of all
/// schematics, with slashes.
#[derive(Clone, Debug)]
pub struct Shelf {
    /// Of all schematics.
    pub folder: PathBuf,
    /// What the keys of the sender's files begin with if everybody has a folder.
    own: Option<String>,
    /// The UUID of a player.
    pub owner: Option<String>,
    follows_links: bool,
    sees_others: bool,
    changes_others: bool,
}

impl Shelf {
    /// The files of a sender. `home` is the folder of the plugin.
    pub fn new(
        home: &Path,
        settings: &settings::Schematics,
        sender: Sender,
        may: impl Fn(&str) -> bool,
    ) -> Self {
        let owner = match sender {
            Sender::Player(id) => Some(uuid(id)),
            _ => None,
        };
        let own = owner.as_ref().filter(|_| settings.per_player);
        Self {
            folder: home.join(&settings.folder),
            own: own.map(|owner| format!("{owner}/")),
            follows_links: settings.allow_symlinks,
            sees_others: may(SEE_OTHERS),
            changes_others: may(CHANGE_OTHERS),
            owner,
        }
    }

    /// The key of a name.
    pub fn key(&self, name: &SchematicName) -> Result<String, Message> {
        let Some(own) = &self.own else {
            return Ok(name.text());
        };
        let text = name.text();
        let folder = name.folder().unwrap_or(&text);
        if !is_uuid(folder) {
            return Ok(format!("{own}{text}"));
        }
        if self.sees_others || own.strip_suffix('/') == Some(folder) {
            Ok(text)
        } else {
            Err(Message::new("schematic.not-seen"))
        }
    }

    /// The key of the folder the sender's names count from, with a slash at its end.
    pub fn top(&self) -> &str {
        self.own.as_deref().unwrap_or_default()
    }

    /// A key as the sender would type it.
    pub fn shown<'a>(&self, key: &'a str) -> &'a str {
        key.strip_prefix(self.top()).unwrap_or(key)
    }

    /// Whether the sender may replace, move or delete a file.
    pub fn may_change(&self, key: &str, known: &Known) -> bool {
        let is_theirs = |own: &String| key.starts_with(own.as_str());
        self.changes_others
            || self.own.as_ref().is_some_and(is_theirs)
            || self.owner.is_some() && known.get(key) == self.owner.as_ref()
    }

    /// The place of a key. A link on the way there is refused unless the settings allow links.
    /// Touches files.
    pub fn path(&self, key: &str) -> Result<PathBuf, Message> {
        let mut path = self.folder.clone();
        for part in key.split('/').filter(|part| !part.is_empty()) {
            path.push(part);
            if self.follows_links {
                continue;
            }
            match fs::symlink_metadata(&path) {
                Ok(data) if data.is_symlink() => {
                    let what = Message::new("schematic.link").arg(part);
                    return Err(what.tone(Tone::Error));
                }
                Ok(_) => {}
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(error) => return Err(failed(&error)),
            }
        }
        Ok(path)
    }

    /// The file that somebody means who types a name, with or without its extension. Touches
    /// files.
    pub fn find(
        &self,
        name: &SchematicName,
        format: Option<&Format>,
    ) -> Result<(String, PathBuf), Message> {
        for key in candidates(&self.key(name)?, format) {
            let path = self.path(&key)?;
            match fs::metadata(&path) {
                // Nothing that waits when it is opened, such as a pipe.
                Ok(data) if data.is_file() => return Ok((key, path)),
                Ok(_) => {}
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(error) => return Err(failed(&error)),
            }
        }
        let what = Message::new("schematic.not-found").arg(name.text());
        Err(what.tone(Tone::Error))
    }

    /// Names that go on like the typed one, folders with a slash at their end. Touches files, but
    /// only a part of a folder.
    pub fn beginning_with(&self, typed: &str, only_folders: bool) -> Vec<String> {
        let (before, last) = typed.rsplit_once('/').unwrap_or(("", typed));
        let key = if before.is_empty() {
            Ok(self.top().to_owned())
        } else {
            SchematicName::parse(before).and_then(|name| self.key(&name))
        };
        let entries = key
            .and_then(|key| self.path(&key))
            .map(|path| fs::read_dir(path).into_iter().flatten().flatten());
        let last = last.to_lowercase();
        let mut found = Vec::new();
        for entry in entries.into_iter().flatten().take(MOST_LOOKED_AT) {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let whole = if before.is_empty() {
                name
            } else {
                format!("{before}/{name}")
            };
            let is_folder = entry.file_type().is_ok_and(|kind| kind.is_dir());
            let fits = is_folder || !only_folders && format_of(&whole).is_some();
            let begins = whole.to_lowercase().contains(&last);
            if fits && begins && SchematicName::parse(&whole).is_ok() {
                found.push(if is_folder { whole + "/" } else { whole });
            }
        }
        found.sort_unstable();
        found
    }
}

fn is_uuid(text: &str) -> bool {
    let parts: Vec<_> = text.split('-').collect();
    let lengths: Vec<_> = parts.iter().map(|part| part.len()).collect();
    lengths == [8, 4, 4, 4, 12]
        && parts
            .iter()
            .all(|part| part.bytes().all(|b| b.is_ascii_hexdigit()))
}
