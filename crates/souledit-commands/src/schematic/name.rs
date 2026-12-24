//! Names of schematics as they are typed. What passes here is a harmless path on every system.

use souledit_core::format::{FORMATS, Format};
use soulkit::command::caller::Caller;
use soulkit::command::suggest::Offers;
use soulkit::command::{Fault, Kind};
use soulkit::message::Message;

use crate::SoulEdit;

/// Extensions of formats we know but cannot read yet, with the names of these formats.
const UNREAD: [(&str, &str); 2] = [("schematic", "legacy"), ("litematic", "litematic")];

/// Names that open a device on Windows, with whatever extension.
const DEVICES: [&str; 4] = ["con", "prn", "aux", "nul"];

/// What no system but one allows, or what means something in a path.
const REFUSED: [char; 9] = ['<', '>', ':', '"', '\\', '|', '?', '*', '/'];

/// Bytes of a folder's or a file's name; more is left for our own additions.
const MOST_BYTES: usize = 200;
/// Folders and file.
const MOST_PARTS: usize = 8;

/// A file or a folder below the folder of schematics.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SchematicName(Vec<String>);

impl SchematicName {
    /// Reads a typed name, or says what is wrong with it.
    pub fn parse(text: &str) -> Result<Self, Message> {
        let parts: Vec<_> = text.split('/').map(str::to_owned).collect();
        if parts.len() > MOST_PARTS {
            return Err(Message::new("schematic.name.deep").arg(MOST_PARTS));
        }
        for part in &parts {
            check(part)?;
        }
        Ok(Self(parts))
    }

    /// The name with slashes.
    pub fn text(&self) -> String {
        self.0.join("/")
    }

    /// The outermost folder, if there is one.
    pub(super) fn folder(&self) -> Option<&str> {
        match self.0.as_slice() {
            [folder, _, ..] => Some(folder),
            _ => None,
        }
    }
}

fn check(part: &str) -> Result<(), Message> {
    if part.is_empty() {
        return Err(Message::new("schematic.name.absolute"));
    }
    if part == "." || part == ".." {
        return Err(Message::new("schematic.name.outside"));
    }
    let is_refused = |c: &char| c.is_control() || REFUSED.contains(c);
    if let Some(refused) = part.chars().find(is_refused) {
        return Err(Message::new("schematic.name.refused").arg(refused.escape_debug().to_string()));
    }
    if part.starts_with(' ') || part.ends_with([' ', '.']) {
        return Err(Message::new("schematic.name.ends"));
    }
    if part.len() > MOST_BYTES {
        return Err(Message::new("schematic.name.long").arg(MOST_BYTES));
    }
    let stem = part.split('.').next().unwrap_or(part).trim_end();
    let stem = stem.to_ascii_lowercase();
    let port = stem
        .strip_prefix("com")
        .or_else(|| stem.strip_prefix("lpt"));
    let is_port = port.is_some_and(|number| {
        let mut digits = number.chars();
        let is_number = |c: char| c.is_ascii_digit() || "¹²³".contains(c);
        digits.next().is_some_and(is_number) && digits.next().is_none()
    });
    if is_port || DEVICES.contains(&stem.as_str()) {
        return Err(Message::new("schematic.name.device").arg(part));
    }
    Ok(())
}

/// The name of the format that files with this name have. The first of several versions stands
/// for all. `None` for files that are none of ours.
pub fn format_of(file: &str) -> Option<&'static str> {
    let (stem, extension) = file.rsplit_once('.')?;
    if stem.is_empty() || stem.ends_with('/') {
        return None;
    }
    let known = FORMATS.iter().map(|format| {
        let name = format.name();
        (format.extension, name.split('.').next().unwrap_or(name))
    });
    let mut all = known.chain(UNREAD);
    all.find(|(known, _)| extension.eq_ignore_ascii_case(known))
        .map(|(_, name)| name)
}

/// The names a file may have that was typed like this, the likeliest first.
pub fn candidates(typed: &str, format: Option<&Format>) -> Vec<String> {
    let mut all = Vec::new();
    if format_of(typed).is_some() {
        all.push(typed.to_owned());
    }
    let ours = FORMATS.iter().map(|format| format.extension);
    let extensions = format.map(|format| format.extension).into_iter();
    for extension in extensions.chain(ours).chain(UNREAD.map(|(known, _)| known)) {
        let name = format!("{typed}.{extension}");
        if !all.contains(&name) {
            all.push(name);
        }
    }
    all
}

/// The name of a new file.
pub fn with_extension(typed: &str, format: &Format) -> String {
    let has_it = typed.rsplit_once('.').is_some_and(|(stem, extension)| {
        !stem.is_empty() && !stem.ends_with('/') && extension.eq_ignore_ascii_case(format.extension)
    });
    if has_it {
        typed.to_owned()
    } else {
        format!("{typed}.{}", format.extension)
    }
}

/// The names of all formats.
pub fn formats() -> impl Iterator<Item = &'static str> {
    FORMATS.iter().map(|format| format.name())
}

/// The extension of the files of a format, also of one we cannot read yet; `None` if there is no
/// such format.
pub fn extension_of(format: &str) -> Option<&'static str> {
    let known = Format::named(format).map(|format| format.extension);
    let mut unread = UNREAD.iter();
    known.or_else(|| {
        let is_it = |(extension, name): &&(&str, &str)| {
            format.eq_ignore_ascii_case(name) || format.eq_ignore_ascii_case(extension)
        };
        unread.find(is_it).map(|&(extension, _)| extension)
    })
}

/// Whether a file has an extension.
pub fn has_extension(file: &str, extension: &str) -> bool {
    file.rsplit_once('.')
        .is_some_and(|(_, own)| own.eq_ignore_ascii_case(extension))
}

pub fn is_format(text: &str) -> bool {
    Format::named(text).is_some()
}

/// The names of the formats that can be written.
pub fn writable() -> String {
    let written = FORMATS.iter().filter(|format| format.is_written());
    let names: Vec<_> = written.map(|format| format.name()).collect();
    names.join(", ")
}

/// Offers what lies in the folder that was typed so far.
pub fn offer(caller: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>, only_folders: bool) {
    if let Some(shelf) = &caller.own().shelf {
        for name in shelf.beginning_with(offers.typed, only_folders) {
            offers.add(&name);
        }
    }
}

/// The name of a schematic.
#[derive(Debug)]
pub struct FileName;

/// The name of a schematic or of a folder with some.
#[derive(Debug)]
pub struct FileOrFolder;

impl Kind<SoulEdit> for FileOrFolder {
    type Value = SchematicName;

    fn parse(&self, text: &str, _: &dyn Caller<SoulEdit>) -> Result<SchematicName, Fault> {
        let name = text.strip_suffix('/').unwrap_or(text);
        SchematicName::parse(name).map_err(|what| Fault::all(text, what))
    }

    fn suggest(&self, caller: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
        offer(caller, offers, false);
    }

    fn explain(&self) -> Message {
        Message::new("schematic.kind.file-or-folder")
    }
}

/// The name of a folder. `.` is the outermost one.
#[derive(Debug)]
pub struct FolderName;

impl Kind<SoulEdit> for FileName {
    type Value = SchematicName;

    fn parse(&self, text: &str, _: &dyn Caller<SoulEdit>) -> Result<SchematicName, Fault> {
        SchematicName::parse(text).map_err(|what| Fault::all(text, what))
    }

    fn suggest(&self, caller: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
        offer(caller, offers, false);
    }

    fn explain(&self) -> Message {
        Message::new("schematic.kind.name")
    }
}

impl Kind<SoulEdit> for FolderName {
    type Value = Option<SchematicName>;

    fn parse(&self, text: &str, _: &dyn Caller<SoulEdit>) -> Result<Self::Value, Fault> {
        let text = text.strip_suffix('/').unwrap_or(text);
        if text == "." {
            return Ok(None);
        }
        let name = SchematicName::parse(text).map_err(|what| Fault::all(text, what))?;
        Ok(Some(name))
    }

    fn suggest(&self, caller: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
        offer(caller, offers, true);
    }

    fn explain(&self) -> Message {
        Message::new("schematic.kind.folder")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::english;

    fn wrong(text: &str) -> String {
        match SchematicName::parse(text) {
            Ok(name) => format!("fine: {}", name.text()),
            Err(what) => english(&what),
        }
    }

    #[test]
    fn only_harmless_names_pass() {
        for fine in [
            "house",
            "my house",
            "a/b/c.schem",
            "Haus-ä_1.v2",
            ".x",
            "house (1)",
            "com10",
            "console",
        ] {
            assert_eq!(wrong(fine), format!("fine: {fine}"));
        }
        for bad in [
            "",
            "/etc/passwd",
            "a//b",
            "a/",
            "..",
            "../a",
            "a/../../b",
            "a/.",
            "C:\\x",
            "a\\..\\b",
            "a:b",
            "a\0b",
            "a\nb",
            "a.",
            "a ",
            " a",
            "a/ b",
            "con",
            "a/NUL.schem",
            "Com1.schem",
            "lpt¹",
            "aux .x",
            "a*",
            "~|",
            "1/2/3/4/5/6/7/8/9",
        ] {
            assert!(!wrong(bad).starts_with("fine"), "{bad:?}");
        }
        assert!(!wrong(&"a".repeat(201)).starts_with("fine"));
    }

    #[test]
    fn an_extension_is_added_unless_it_is_there() {
        let [sponge, structure] =
            ["sponge.3", "structure"].map(|name| Format::named(name).unwrap());
        let new = |typed| {
            [
                with_extension(typed, sponge),
                with_extension(typed, structure),
            ]
        };
        assert_eq!(new("a"), ["a.schem", "a.nbt"]);
        assert_eq!(new("a.v2"), ["a.v2.schem", "a.v2.nbt"]);
        assert_eq!(new("a.SCHEM"), ["a.SCHEM", "a.SCHEM.nbt"]);
        assert_eq!(new("b/.nbt"), ["b/.nbt.schem", "b/.nbt.nbt"]);

        assert_eq!(
            candidates("a", None),
            ["a.schem", "a.nbt", "a.schematic", "a.litematic"]
        );
        assert_eq!(candidates("a", Some(structure))[0], "a.nbt");
        assert_eq!(candidates("a.nbt", None)[0], "a.nbt");
        // Never something that is no schematic.
        assert_eq!(candidates("config.toml", None)[0], "config.toml.schem");
    }
}
