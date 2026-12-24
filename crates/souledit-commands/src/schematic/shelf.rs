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
    /// Whether a file with this name is one of them.
    fits: fn(&str) -> bool,
}

/// Whether a name is that of a schematic.
fn is_schematic(name: &str) -> bool {
    format_of(name).is_some()
}

/// Whether a name is that of an image.
fn is_image(name: &str) -> bool {
    let extension = name.rsplit_once('.').map(|(_, extension)| extension);
    extension.is_some_and(|extension| extension.eq_ignore_ascii_case("png"))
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
            fits: is_schematic,
        }
    }

    /// The files in the folder of another plugin, for that plugin.
    pub fn of_plugin(folder: PathBuf, settings: &settings::Schematics) -> Self {
        Self {
            folder,
            own: None,
            follows_links: settings.allow_symlinks,
            sees_others: true,
            changes_others: true,
            owner: None,
            fits: is_schematic,
        }
    }

    /// The images for brushes, which are everybody's. `home` is the folder of the plugin.
    pub fn of_images(home: &Path, settings: &settings::Brushes) -> Self {
        Self {
            folder: home.join(&settings.image_folder),
            own: None,
            owner: None,
            follows_links: false,
            sees_others: false,
            changes_others: false,
            fits: is_image,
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

    /// Whether the sender may use the folders of others.
    pub const fn sees_others(&self) -> bool {
        self.sees_others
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
        let found = self.first(candidates(&self.key(name)?, format))?;
        found.ok_or_else(|| {
            let what = Message::new("schematic.not-found").arg(name.text());
            what.tone(Tone::Error)
        })
    }

    /// The image that somebody means who types a name, with or without its extension. Touches
    /// files.
    pub fn image(&self, name: &SchematicName) -> Result<PathBuf, Message> {
        let mut file = name.text();
        if !(self.fits)(&file) {
            file.push_str(".png");
        }
        let found = self.first(vec![file])?;
        found.map(|(_, path)| path).ok_or_else(|| {
            let what = Message::new("brush.image.not-found").arg(name.text());
            what.tone(Tone::Error)
        })
    }

    /// The schematics of a name with their keys: that file, or those right in that folder, but at
    /// most so many. `too_many` says that there are more. Touches files.
    pub fn files(
        &self,
        name: &SchematicName,
        (most, too_many): (usize, &'static str),
    ) -> Result<Vec<(String, PathBuf)>, Message> {
        let key = self.key(name)?;
        let folder = self.path(&key)?;
        if !folder.is_dir() {
            return Ok(vec![self.find(name, None)?]);
        }
        let entries = fs::read_dir(folder).map_err(|error| failed(&error))?;
        let mut found = Vec::new();
        for entry in entries.flatten() {
            let Ok(file) = entry.file_name().into_string() else {
                continue;
            };
            if !(self.fits)(&file) || SchematicName::parse(&file).is_err() {
                continue;
            }
            let file = format!("{key}/{file}");
            let path = self.path(&file)?;
            if path.is_file() {
                found.push((file, path));
            }
            if found.len() > most {
                let what = Message::new(too_many);
                return Err(what.arg(most).arg(name.text()).tone(Tone::Error));
            }
        }
        if found.is_empty() {
            let what = Message::new("brush.populateschematic.empty").arg(name.text());
            return Err(what.tone(Tone::Error));
        }
        found.sort_unstable();
        Ok(found)
    }

    /// The first of these keys that is a file.
    fn first(&self, keys: Vec<String>) -> Result<Option<(String, PathBuf)>, Message> {
        for key in keys {
            let path = self.path(&key)?;
            match fs::metadata(&path) {
                // Nothing that waits when it is opened, such as a pipe.
                Ok(data) if data.is_file() => return Ok(Some((key, path))),
                Ok(_) => {}
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(error) => return Err(failed(&error)),
            }
        }
        Ok(None)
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
            let fits = is_folder || !only_folders && (self.fits)(&whole);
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
