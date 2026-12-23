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

/// How a command is written. Only what must not be forgotten is asked for at once, so a new field
/// changes no command.
///
/// ```ignore
/// pub const COMMAND: Command = Command::new(&["/set"], "plugin.region.set", |given, call| {
///     let input = Input::read(given)?;
///     …
/// })
/// .text("region.set")
/// .takes(Input::PARAMS);
/// ```
impl<R> CommandSpec<R> {
    /// A command of its own for everybody, without arguments. `R` has to be known here, as it is in
    /// `Command`: the types of a closure's arguments come from it.
    pub const fn new(names: &'static [&'static str], permission: &'static str, run: R) -> Self {
        Self {
            group: None,
            names,
            familiar: &[],
            permission,
            sender: SenderKind::Any,
            text: "",
            params: &[],
            run,
        }
    }

    /// Puts it into a group.
    #[must_use]
    pub const fn within(mut self, group: &'static Group) -> Self {
        self.group = Some(group);
        self
    }

    /// The beginning of its text keys: `<text>.help`, and `<text>.flag-a` for each flag.
    #[must_use]
    pub const fn text(mut self, text: &'static str) -> Self {
        self.text = text;
        self
    }

    /// Its arguments, declared with `arguments!`.
    #[must_use]
    pub const fn takes(mut self, params: &'static [Param]) -> Self {
        self.params = params;
        self
    }

    /// Only players in the game can use it.
    #[must_use]
    pub const fn player(mut self) -> Self {
        self.sender = SenderKind::Player;
        self
    }

    /// Names of its own, outside of the group, that can be switched off.
    #[must_use]
    pub const fn familiar(mut self, names: &'static [&'static str]) -> Self {
        self.familiar = names;
        self
    }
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

#[cfg(test)]
mod tests {
    use super::super::args::{Switch, arguments};
    use super::*;

    type Double = CommandSpec<fn(&str, u32) -> usize>;

    const GROUP: Group = Group {
        names: &["group"],
        familiar: &[],
    };

    arguments! {
        #[allow(dead_code, reason = "only its description is looked at")]
        struct Input {
            twice: bool = Switch('t'),
        }
    }

    #[test]
    fn a_built_command_is_the_same_as_one_written_out() {
        const PLAIN: Double = Double::new(&["/plain"], "x.plain", |text, more| {
            text.len() + usize::try_from(more).unwrap()
        });
        const BUILT: Double = Double::new(&["a", "b"], "x.a", |text, _| text.len())
            .within(&GROUP)
            .text("x.a")
            .takes(Input::PARAMS)
            .player()
            .familiar(&["/c"]);
        let written = Double {
            group: Some(&GROUP),
            names: &["a", "b"],
            familiar: &["/c"],
            permission: "x.a",
            sender: SenderKind::Player,
            text: "x.a",
            params: Input::PARAMS,
            run: |text, _| text.len(),
        };
        let shown = |command: &Double| {
            let CommandSpec {
                group,
                names,
                familiar,
                permission,
                sender,
                text,
                params,
                run,
            } = command;
            format!(
                "{:?}",
                (
                    group,
                    names,
                    familiar,
                    permission,
                    sender,
                    text,
                    params,
                    run("abc", 1)
                )
            )
        };
        assert_eq!(shown(&BUILT), shown(&written));
        assert_eq!(
            (PLAIN.typed(), PLAIN.usage()),
            ("//plain".into(), String::new())
        );
        assert_eq!((PLAIN.group, PLAIN.sender), (None, SenderKind::Any));
        assert_eq!((PLAIN.run)("abc", 2), 5);
    }
}
