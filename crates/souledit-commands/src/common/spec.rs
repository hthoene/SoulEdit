//! Descriptions of commands. Registration and permissions are derived from them.

/// Commands that share a first word: `/group command`.
#[derive(Debug, PartialEq, Eq)]
pub struct Group {
    /// The first word and its aliases, without the slash the player types.
    pub names: &'static [&'static str],
}

/// A command; `R` is what it runs.
#[derive(Debug)]
pub struct CommandSpec<R: 'static> {
    /// The group it belongs to; `None` for a command of its own.
    pub group: Option<&'static Group>,
    /// Name and aliases, without the slash the player types.
    pub names: &'static [&'static str],
    /// The permission it needs. Operators have it by default.
    pub permission: &'static str,
    /// What it runs.
    pub run: R,
}
