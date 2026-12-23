//! Descriptions of commands. Registration, permissions, usage and help are derived from them.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use super::args::{Param, Role};
use super::message::Message;

/// Declares the modules of an area and lists the `COMMAND` of each: `area! { help, version }`.
macro_rules! area {
    ($($name:ident),* $(,)?) => {
        $(mod $name;)*

        /// The commands of this area.
        pub const COMMANDS: &[&crate::Command] = &[$(&$name::COMMAND),*];
    };
}
pub(crate) use area;

/// Commands that share a first word: `/group command`.
#[derive(Debug, PartialEq, Eq)]
pub struct Group {
    /// The first word and its aliases, without the slash the player types.
    pub names: &'static [&'static str],
    /// Aliases that can be switched off.
    pub familiar: &'static [&'static str],
}

/// A command; `R` is what it runs.
#[derive(Debug)]
pub struct CommandSpec<R: 'static> {
    /// The group it belongs to; `None` for a command of its own.
    pub group: Option<&'static Group>,
    /// Name and aliases, without the slash the player types. A name that begins with a slash is
    /// typed with two; one that does not answers to both.
    pub names: &'static [&'static str],
    /// Names of its own, outside of the group, that can be switched off.
    pub familiar: &'static [&'static str],
    /// The permission it needs. Operators have it by default.
    pub permission: &'static str,
    /// Who can use it.
    pub sender: SenderKind,
    /// The beginning of its text keys: `<text>.help`, and `<text>.flag-a` for each flag.
    pub text: &'static str,
    /// Its arguments, declared with `arguments!`.
    pub params: &'static [Param],
    /// What it runs.
    pub run: R,
}

/// Who can use a command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SenderKind {
    /// Everybody.
    Any,
    /// Only players in the game.
    Player,
}

impl<R> CommandSpec<R> {
    /// The command as typed by its first name: `//name` or `/group name`.
    pub fn typed(&self) -> String {
        let name = self.names.first().copied().unwrap_or_default();
        match self.group.and_then(|group| group.names.first()) {
            Some(group) => format!("/{group} {name}"),
            None => format!("/{name}"),
        }
    }

    /// The arguments as shown to players: `<pattern> [count=1] [-a] [-m <mask>]`.
    pub fn usage(&self) -> String {
        let mut usage = String::new();
        for param in self.params {
            let name = param.name;
            // Writing to a string cannot fail.
            let _ = match param.shape.role() {
                Role::Required => write!(usage, " <{name}>"),
                Role::Optional => write!(usage, " [{name}]"),
                Role::Default(text) => write!(usage, " [{name}={text}]"),
                Role::Many => write!(usage, " [{name}…]"),
                Role::Switch(letter) => write!(usage, " [-{letter}]"),
                Role::Setting(letter) => write!(usage, " [-{letter} <{name}>]"),
                Role::Ignored(_) => Ok(()),
            };
        }
        usage
    }

    /// What it does, in one sentence.
    pub fn help(&self) -> Message {
        Message::new(format!("{}.help", self.text))
    }

    /// What a flag does.
    pub fn flag_help(&self, letter: char) -> Message {
        Message::new(format!("{}.flag-{letter}", self.text))
    }

    /// Whether a name, with or without slashes, is one of its own.
    pub fn is_called(&self, name: &str) -> bool {
        let name = name.trim_start_matches('/');
        let mut names = self.names.iter().chain(self.familiar);
        !name.is_empty() && names.any(|own| own.trim_start_matches('/') == name)
    }
}

/// What a first word stands for.
#[derive(Debug)]
pub enum Root<R: 'static> {
    /// One command.
    Command(&'static CommandSpec<R>),
    /// A group with its commands.
    Group(&'static Group, Vec<&'static CommandSpec<R>>),
}

/// Whether names that can be switched off are wanted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Familiar {
    /// All names.
    With,
    /// Only the plugin's own.
    Without,
}

/// All first words, without the slash the player types.
pub fn roots<R>(
    commands: impl Iterator<Item = &'static CommandSpec<R>>,
    familiar: Familiar,
) -> BTreeMap<String, Root<R>> {
    let mut roots = BTreeMap::new();
    // `/size` and `//size` can be two commands. Names as declared go before those with a slash
    // more.
    let mut doubled = Vec::new();
    let wanted = |names: &'static [&'static str]| match familiar {
        Familiar::With => names,
        Familiar::Without => &[],
    };
    for command in commands {
        let own = if command.group.is_none() {
            command.names
        } else {
            &[]
        };
        for name in wanted(command.familiar).iter().chain(own) {
            roots.insert((*name).to_owned(), Root::Command(command));
            doubled.extend(with_two_slashes(name).map(|name| (name, command)));
        }
        let Some(group) = command.group else {
            continue;
        };
        for name in spellings(group.names).chain(spellings(wanted(group.familiar))) {
            let root = roots
                .entry(name)
                .or_insert_with(|| Root::Group(group, Vec::new()));
            if let Root::Group(_, commands) = root {
                commands.push(command);
            }
        }
    }
    for (name, command) in doubled {
        roots.entry(name).or_insert(Root::Command(command));
    }
    roots
}

/// The names as registered: `schem` also as `/schem`, so that both `/schem` and `//schem` work.
/// Names made of symbols only exist as they are.
fn spellings(names: &'static [&'static str]) -> impl Iterator<Item = String> {
    names
        .iter()
        .flat_map(|name| std::iter::once((*name).to_owned()).chain(with_two_slashes(name)))
}

fn with_two_slashes(name: &str) -> Option<String> {
    name.starts_with(char::is_alphanumeric)
        .then(|| format!("/{name}"))
}
