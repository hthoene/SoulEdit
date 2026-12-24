//! `/schem list`: shows folders and files.

use std::fs::{self, ReadDir};
use std::io::ErrorKind;
use std::time::SystemTime;

use soulkit::arguments;
use soulkit::command::caller::Caller;
use soulkit::command::kind::PAGE;
use soulkit::command::page::page;
use soulkit::command::suggest::Offers;
use soulkit::command::{Fault, Kind, Optional, Setting, Switch};
use soulkit::message::{Click, Message, Tone};

use super::name::{SchematicName, format_of, offer};
use super::{GROUP, Shelf, failed};
use crate::{Command, Outcome, SoulEdit, Task};

/// Names kept at most: some 100 bytes each.
const MOST: usize = 10_000;
/// Entries looked at at most, so that links in a circle come to an end.
const MOST_SEEN: usize = 200_000;
/// Entries looked at in a step.
const AT_ONCE: usize = 64;

/// A folder, or a part of the names.
#[derive(Debug)]
struct FolderOrPart;

impl Kind<SoulEdit> for FolderOrPart {
    type Value = String;

    fn parse(&self, text: &str, _: &dyn Caller<SoulEdit>) -> Result<String, Fault> {
        Ok(text.to_owned())
    }

    fn suggest(&self, caller: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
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
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Order {
    Name,
    Oldest,
    Newest,
}

/// A search on its way.
struct List {
    shelf: Shelf,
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

pub const COMMAND: Command = Command::with(&["list", "all", "ls"], "souledit.schematic.list", |given, call| {
        let input = Input::read(given)?;
        let order = match input {
            Input { newest: true, .. } => Order::Newest,
            Input { oldest: true, .. } => Order::Oldest,
            _ => Order::Name,
        };
        Ok(Outcome::now(List {
            shelf: call.shelf(),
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
        self.shelf.top().clone_into(&mut self.from);
        if let Some(typed) = &self.typed {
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
            let is_file = kind.is_file() && format_of(&name).is_some();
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
            (Some(typed), Some(_)) => Message::new("schematic.list.matching").arg(typed.as_str()),
            (Some(_), None) => Message::new("schematic.list.folder").arg(folder),
            (None, _) => Message::new("schematic.list.title"),
        };
        let mut again = COMMAND.typed();
        if let Some(typed) = &self.typed {
            again = format!("{again} {}", quoted(typed));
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
            .arg(size(bytes))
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

/// A number of bytes, rounded up.
pub fn size(bytes: u64) -> String {
    const MB: u64 = 1 << 20;
    if bytes < MB {
        return format!("{} KB", bytes.div_ceil(1024));
    }
    let tenths = (bytes * 10).div_ceil(MB);
    format!("{}.{} MB", tenths / 10, tenths % 10)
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
    fn sizes_and_quotes() {
        assert_eq!([0, 1, 1025, 1 << 20, 1_600_000].map(size), ["0 KB", "1 KB", "2 KB", "1.0 MB", "1.6 MB"]);
        assert_eq!(["a/b.schem", "my house", "a[1]", "-x"].map(quoted), ["a/b.schem", "\"my house\"", "\"a[1]\"", "\"-x\""]);
    }
}
