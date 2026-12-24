//! `/schem list`: shows folders and files, all or those the player has saved.

use std::fs::{self, ReadDir};
use std::io::ErrorKind;
use std::sync::Arc;
use std::time::SystemTime;

use soulkit::arguments;
use soulkit::command::caller::Caller;
use soulkit::command::kind::PAGE;
use soulkit::command::page::page;
use soulkit::command::suggest::Offers;
use soulkit::command::{Fault, Kind, Optional, Setting, Switch};
use soulkit::message::{Click, Message, Tone};

use super::name::{SchematicName, extension_of, format_of, has_extension, offer};
use super::owners::{self, Known};
use super::{FormatName, GROUP, Schematics, Shelf, failed, no_format};
use crate::edit::file_size;
use crate::{Command, Outcome, SoulEdit, Task};

/// Names kept at most: some 100 bytes each.
const MOST: usize = 10_000;
/// Entries looked at at most, so that links in a circle come to an end.
const MOST_SEEN: usize = 200_000;
/// Entries looked at in a step.
const AT_ONCE: usize = 64;

/// Stands for the files that the player has saved.
const MINE: &str = "mine";
/// Stands for all files, those in subfolders too.
const GLOBAL: &str = "global";

/// A folder, a part of the names, or one of the words above.
#[derive(Debug)]
struct FolderOrPart;

impl Kind<SoulEdit> for FolderOrPart {
    type Value = String;

    fn parse(&self, text: &str, _: &dyn Caller<SoulEdit>) -> Result<String, Fault> {
        Ok(text.to_owned())
    }

    fn suggest(&self, caller: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
        offers.add(MINE);
        offers.add(GLOBAL);
        offer(caller, offers, true);
    }

    fn explain(&self) -> Message {
        Message::new("schematic.kind.folder-or-part")
    }
}

arguments! {
    struct Input for SoulEdit {
        folder: Option<String> = Optional(FolderOrPart),
        oldest: bool = Switch('d'),
        newest: bool = Switch('n'),
        page: Option<usize> = Setting('p', PAGE),
        format: Option<String> = Setting('f', FormatName),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Order {
    Name,
    Oldest,
    Newest,
}

/// What the list is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum About {
    /// A folder, or names with a part.
    Typed,
    /// What the player has saved.
    Mine,
    /// All files.
    Global,
}

/// A search on its way.
struct List {
    shelf: Shelf,
    all: Arc<Schematics>,
    about: About,
    /// The format that was typed, and the extension of its files.
    format: Option<(String, &'static str)>,
    typed: Option<String>,
    order: Order,
    page: Option<usize>,
    /// The key of the folder the list is about, and what the names must contain.
    from: String,
    part: Option<String>,
    /// The folder that is read, and its key.
    open: Option<(ReadDir, String)>,
    is_begun: bool,
    /// The keys of folders still to be searched.
    folders: Vec<String>,
    found: Vec<Found>,
    seen: usize,
}

struct Found {
    key: String,
    is_folder: bool,
    changed: Option<SystemTime>,
}

pub const COMMAND: Command = Command::with(&["list", "all", "ls", "show"], "souledit.schematic.list", |given, call| {
        let input = Input::read(given)?;
        let order = match input {
            Input { newest: true, .. } => Order::Newest,
            Input { oldest: true, .. } => Order::Oldest,
            _ => Order::Name,
        };
        let format = input.format.map(|format| match extension_of(&format) {
            Some(extension) => Ok((format, extension)),
            None => Err(no_format(&format)),
        });
        let about = match input.folder.as_deref() {
            Some(word) if word.eq_ignore_ascii_case(MINE) => About::Mine,
            Some(word) if word.eq_ignore_ascii_case(GLOBAL) => About::Global,
            _ => About::Typed,
        };
        let shelf = call.shelf();
        if about == About::Mine && shelf.owner.is_none() {
            return Err(Message::new("common.players-only").into());
        }
        Ok(Outcome::now(List {
            shelf,
            all: Arc::clone(&call.state.schematics),
            about,
            format: format.transpose()?,
            typed: input.folder,
            order,
            page: input.page,
            from: String::new(),
            part: None,
            open: None,
            is_begun: false,
            folders: Vec::new(),
            found: Vec::new(),
            seen: 0,
        }))
    })
.within(&GROUP)
.text("schematic.list")
.takes(Input::PARAMS);

impl List {
    /// Finds out whether a folder was typed or a part of names.
    fn begin(&mut self) -> Result<(), Message> {
        if self.about == About::Mine {
            return self.find_mine();
        }
        if self.about == About::Global {
            // Any name has this part.
            self.part = Some(String::new());
        }
        if self.about == About::Typed || !self.shelf.sees_others() {
            self.shelf.top().clone_into(&mut self.from);
        }
        if let Some(typed) = self.typed.as_ref().filter(|_| self.about == About::Typed) {
            let name = SchematicName::parse(typed.strip_suffix('/').unwrap_or(typed));
            let folder = name.ok().map(|name| self.shelf.key(&name)).transpose()?;
            match folder {
                Some(key) if self.shelf.path(&key)?.is_dir() => self.from = key + "/",
                _ => self.part = Some(typed.to_lowercase()),
            }
        }
        let path = self.shelf.path(&self.from)?;
        match fs::read_dir(path) {
            Ok(entries) => self.open = Some((entries, self.from.clone())),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(failed(&error)),
        }
        Ok(())
    }

    /// Looks up what the player has saved.
    fn find_mine(&mut self) -> Result<(), Message> {
        let owner = self.shelf.owner.clone().unwrap_or_default();
        let list = |known: &mut Known| owners::of(known, &owner).cloned().collect::<Vec<_>>();
        let keys = self.all.owners.with(&self.shelf.folder, list);
        self.shelf.top().clone_into(&mut self.from);
        for key in keys.map_err(|error| failed(&error))? {
            let path = self.shelf.path(&key).ok().filter(|path| path.is_file());
            if let Some(path) = path.filter(|_| self.has_format(&key)) {
                let changed = fs::metadata(path).and_then(|data| data.modified()).ok();
                self.found.push(Found {
                    key,
                    is_folder: false,
                    changed: changed.filter(|_| self.order != Order::Name),
                });
            }
        }
        Ok(())
    }

    /// Whether a file has the format that was asked for.
    fn has_format(&self, key: &str) -> bool {
        let format = self.format.as_ref();
        format.is_none_or(|(_, extension)| has_extension(key, extension))
    }

    /// Looks at a few entries; `true` when there are no more.
    fn search(&mut self) -> bool {
        for _ in 0..AT_ONCE {
            let Some((entries, folder)) = &mut self.open else {
                let Some(next) = self.folders.pop() else {
                    return true;
                };
                // A folder that is gone meanwhile, or that nobody may read, has nothing to show.
                let path = self.shelf.path(&next).ok();
                let entries = path.and_then(|path| fs::read_dir(path).ok());
                self.open = entries.map(|entries| (entries, next));
                continue;
            };
            let Some(entry) = entries.next() else {
                self.open = None;
                continue;
            };
            self.seen += 1;
            if self.seen > MOST_SEEN || self.found.len() > MOST {
                return true;
            }
            let Some((name, entry)) = entry.ok().and_then(|entry| {
                let name = entry.file_name().into_string().ok()?;
                Some((format!("{folder}{name}"), entry))
            }) else {
                continue;
            };
            // What nobody can type is not shown.
            if SchematicName::parse(&name).is_err() {
                continue;
            }
            let Ok(mut kind) = entry.file_type() else {
                continue;
            };
            if kind.is_symlink() {
                match self.shelf.path(&name).map(fs::metadata) {
                    Ok(Ok(data)) => kind = data.file_type(),
                    _ => continue,
                }
            }
            let is_file = kind.is_file() && format_of(&name).is_some() && self.has_format(&name);
            let is_wanted = match &self.part {
                None => is_file || kind.is_dir(),
                Some(part) => {
                    if kind.is_dir() {
                        self.folders.push(format!("{name}/"));
                    }
                    is_file && self.shelf.shown(&name).to_lowercase().contains(part)
                }
            };
            if !is_wanted {
                continue;
            }
            let is_sorted = self.order == Order::Name || kind.is_dir();
            let changed = (!is_sorted)
                .then(|| self.shelf.path(&name).ok().and_then(|path| fs::metadata(path).ok()))
                .and_then(|data| data?.modified().ok());
            self.found.push(Found {
                key: name,
                is_folder: kind.is_dir(),
                changed,
            });
        }
        false
    }

    /// One page of what was found.
    fn show(&mut self) -> Vec<Message> {
        let is_cut = self.found.len() > MOST || self.seen > MOST_SEEN;
        self.found.truncate(MOST);
        self.found.sort_by_cached_key(|found| {
            let since = found.changed.and_then(|at| at.duration_since(SystemTime::UNIX_EPOCH).ok());
            let since = since.map_or(0, |since| i128::try_from(since.as_nanos()).unwrap_or(0));
            let since = if self.order == Order::Newest { -since } else { since };
            (!found.is_folder, since, found.key.to_lowercase())
        });
        let folder = self.shelf.shown(&self.from).trim_end_matches('/');
        let title = match (&self.typed, &self.part) {
            _ if self.about == About::Mine => Message::new("schematic.list.mine"),
            _ if self.about == About::Global => Message::new("schematic.list.global"),
            (Some(typed), Some(_)) => Message::new("schematic.list.matching").arg(typed.as_str()),
            (Some(_), None) => Message::new("schematic.list.folder").arg(folder),
            (None, _) => Message::new("schematic.list.title"),
        };
        let mut again = COMMAND.typed();
        if let Some(typed) = &self.typed {
            again = format!("{again} {}", quoted(typed));
        }
        if let Some((format, _)) = &self.format {
            again = format!("{again} -f {format}");
        }
        match self.order {
            Order::Name => {}
            Order::Oldest => again.push_str(" -d"),
            Order::Newest => again.push_str(" -n"),
        }
        let shown = page(title, &self.found, self.page, &again, |found| self.line(found));
        let mut lines = match shown {
            Ok(lines) => lines,
            Err(fault) => return vec![fault.what.tone(Tone::Error)],
        };
        if self.found.is_empty() {
            lines.push(Message::new("schematic.list.nothing").tone(Tone::Quiet));
        }
        if is_cut {
            lines.push(Message::new("schematic.list.cut").arg(self.found.len()).tone(Tone::Error));
        }
        lines
    }

    fn line(&self, found: &Found) -> Message {
        let whole = self.shelf.shown(&found.key);
        // Names in a folder without that folder, which the title names.
        let name = found.key.strip_prefix(&self.from).unwrap_or(whole);
        if found.is_folder {
            let open = Click::Run(format!("{} {}", COMMAND.typed(), quoted(whole)));
            let explained = Message::new("schematic.list.open").arg(whole);
            let name = Message::text(format!("{name}/")).tone(Tone::Accent);
            return name.click(open).hover(explained);
        }
        let load = format!("{} {}", super::load::COMMAND.typed(), quoted(whole));
        let data = self.shelf.path(&found.key).ok().and_then(|path| fs::metadata(path).ok());
        let bytes = data.map_or(0, |data| data.len());
        Message::new("schematic.list.line")
            .arg(Message::text(name).tone(Tone::Saved))
            .arg(file_size(bytes))
            .arg(format_of(name).unwrap_or_default())
            .click(Click::Suggest(load))
    }
}

/// A text as one argument.
pub fn quoted(text: &str) -> String {
    let is_plain = |c: char| c.is_alphanumeric() || "/._-".contains(c);
    if text.chars().all(is_plain) && !text.starts_with('-') {
        text.to_owned()
    } else {
        let text = text.replace('\\', "\\\\").replace('"', "\\\"");
        format!("\"{text}\"")
    }
}

impl Task for List {
    fn step(&mut self) -> Option<Vec<Message>> {
        if !self.is_begun {
            self.is_begun = true;
            return self.begin().err().map(|what| vec![what]);
        }
        self.search().then(|| self.show())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_with_spaces_are_quoted() {
        assert_eq!(["a/b.schem", "my house", "a[1]", "-x"].map(quoted), ["a/b.schem", "\"my house\"", "\"a[1]\"", "\"-x\""]);
    }
}
