//! The arguments of a command: their description, and which typed piece belongs to which.
//!
//! ```ignore
//! arguments! {
//!     struct Input {
//!         pattern: String = Required(Word),
//!         count: u32 = Or(Whole(1, 100), "1"),
//!         page: Option<usize> = Setting('p', PAGE),
//!         air: bool = Switch('a'),
//!     }
//! }
//! ```
//!
//! From this come `Input::PARAMS` for the description of the command and `Input::read`.

use std::fmt::Debug;

use super::caller::Caller;
use super::fault::Fault;
use super::kind::{AnyKind, Kind, Rest};
use super::line::{Token, split};
use super::message::Message;

/// Declares the arguments of a command: see the module's documentation.
macro_rules! arguments {
    ($(#[$meta:meta])* struct $name:ident { $($field:ident: $out:ty = $form:expr),* $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug)]
        struct $name { $($field: $out),* }

        $(#[$meta])*
        impl $name {
            const PARAMS: &'static [$crate::common::args::Param] = &[$(
                $crate::common::args::Param { name: stringify!($field), shape: &$form }
            ),*];

            fn read(
                given: &mut $crate::common::args::Reader<'_>,
            ) -> Result<Self, $crate::common::fault::Fault> {
                Ok(Self { $($field: given.next(&$form)?),* })
            }
        }
    };
}
pub(crate) use arguments;

/// One argument in the description of a command.
#[derive(Clone, Copy, Debug)]
pub struct Param {
    /// Its name in the usage.
    pub name: &'static str,
    /// Where it stands and what it takes.
    pub shape: &'static dyn Shape,
}

/// Where an argument stands and what it takes, whatever its values are.
pub trait Shape: Debug + Sync {
    /// Where it stands.
    fn role(&self) -> Role;

    /// What it takes; `None` for flags without a value.
    fn kind(&self) -> Option<&dyn AnyKind>;
}

/// Where an argument stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// In its place, always.
    Required,
    /// In its place, if at all.
    Optional,
    /// In its place; this text counts when it is missing.
    Default(&'static str),
    /// Any number of pieces from its place on.
    Many,
    /// Anywhere, as a flag with this letter.
    Switch(char),
    /// Anywhere, behind a flag with this letter.
    Setting(char),
    /// A flag that no longer does anything.
    Ignored(char),
}

impl Role {
    /// The letter of a flag.
    pub const fn letter(self) -> Option<char> {
        match self {
            Self::Switch(letter) | Self::Setting(letter) | Self::Ignored(letter) => Some(letter),
            _ => None,
        }
    }
}

/// An argument and the type of its values.
pub trait Form: Shape {
    /// What the command gets.
    type Out;

    /// Reads the pieces that belong to the argument.
    fn read(
        &self,
        given: &mut dyn Iterator<Item = Token<'_>>,
        caller: &dyn Caller,
    ) -> Result<Self::Out, Fault>;
}

/// An argument that must be there.
#[derive(Debug)]
pub struct Required<K>(pub K);
/// An argument that may be missing.
#[derive(Debug)]
pub struct Optional<K>(pub K);
/// An argument that is as good as typed like this when it is missing.
#[derive(Debug)]
pub struct Or<K>(pub K, pub &'static str);
/// Any number of arguments of the same type.
#[derive(Debug)]
pub struct Many<K>(pub K);
/// A flag.
#[derive(Debug)]
pub struct Switch(pub char);
/// A flag with a value behind it.
#[derive(Debug)]
pub struct Setting<K>(pub char, pub K);
/// A flag of older versions: accepted, without effect.
#[derive(Debug)]
pub struct Ignored(pub char);

/// Reads one piece; a fault is moved from the text of the piece to its place in the line.
fn parse<K: Kind>(kind: &K, token: &Token<'_>, caller: &dyn Caller) -> Result<K::Value, Fault> {
    let text = token.text();
    kind.parse(&text, caller).map_err(|fault| {
        let at = if fault.at == (0..text.len()) {
            token.start..token.end()
        } else {
            token.place(fault.at.start)..token.place(fault.at.end)
        };
        Fault::new(at, fault.what)
    })
}

impl<K: Kind> Shape for Required<K> {
    fn role(&self) -> Role {
        Role::Required
    }
    fn kind(&self) -> Option<&dyn AnyKind> {
        Some(&self.0)
    }
}

impl<K: Kind> Form for Required<K> {
    type Out = K::Value;

    fn read(
        &self,
        given: &mut dyn Iterator<Item = Token<'_>>,
        caller: &dyn Caller,
    ) -> Result<K::Value, Fault> {
        match given.next() {
            Some(token) => parse(&self.0, &token, caller),
            // `assign` has made sure that it is there.
            None => Err(Fault::end(Message::new("common.missing").arg(""))),
        }
    }
}

impl<K: Kind> Shape for Optional<K> {
    fn role(&self) -> Role {
        Role::Optional
    }
    fn kind(&self) -> Option<&dyn AnyKind> {
        Some(&self.0)
    }
}

impl<K: Kind> Form for Optional<K> {
    type Out = Option<K::Value>;

    fn read(
        &self,
        given: &mut dyn Iterator<Item = Token<'_>>,
        caller: &dyn Caller,
    ) -> Result<Self::Out, Fault> {
        given
            .next()
            .map(|token| parse(&self.0, &token, caller))
            .transpose()
    }
}

impl<K: Kind> Shape for Or<K> {
    fn role(&self) -> Role {
        Role::Default(self.1)
    }
    fn kind(&self) -> Option<&dyn AnyKind> {
        Some(&self.0)
    }
}

impl<K: Kind> Form for Or<K> {
    type Out = K::Value;

    fn read(
        &self,
        given: &mut dyn Iterator<Item = Token<'_>>,
        caller: &dyn Caller,
    ) -> Result<K::Value, Fault> {
        match given.next() {
            Some(token) => parse(&self.0, &token, caller),
            None => self
                .0
                .parse(self.1, caller)
                .map_err(|fault| Fault::end(fault.what)),
        }
    }
}

impl<K: Kind> Shape for Many<K> {
    fn role(&self) -> Role {
        Role::Many
    }
    fn kind(&self) -> Option<&dyn AnyKind> {
        Some(&self.0)
    }
}

impl<K: Kind> Form for Many<K> {
    type Out = Vec<K::Value>;

    fn read(
        &self,
        given: &mut dyn Iterator<Item = Token<'_>>,
        caller: &dyn Caller,
    ) -> Result<Self::Out, Fault> {
        given.map(|token| parse(&self.0, &token, caller)).collect()
    }
}

impl Shape for Switch {
    fn role(&self) -> Role {
        Role::Switch(self.0)
    }
    fn kind(&self) -> Option<&dyn AnyKind> {
        None
    }
}

impl Form for Switch {
    type Out = bool;

    fn read(
        &self,
        given: &mut dyn Iterator<Item = Token<'_>>,
        _: &dyn Caller,
    ) -> Result<bool, Fault> {
        Ok(given.next().is_some())
    }
}

impl<K: Kind> Shape for Setting<K> {
    fn role(&self) -> Role {
        Role::Setting(self.0)
    }
    fn kind(&self) -> Option<&dyn AnyKind> {
        Some(&self.1)
    }
}

impl<K: Kind> Form for Setting<K> {
    type Out = Option<K::Value>;

    fn read(
        &self,
        given: &mut dyn Iterator<Item = Token<'_>>,
        caller: &dyn Caller,
    ) -> Result<Self::Out, Fault> {
        given
            .next()
            .map(|token| parse(&self.1, &token, caller))
            .transpose()
    }
}

impl Shape for Ignored {
    fn role(&self) -> Role {
        Role::Ignored(self.0)
    }
    fn kind(&self) -> Option<&dyn AnyKind> {
        None
    }
}

impl Form for Ignored {
    type Out = ();

    fn read(&self, _: &mut dyn Iterator<Item = Token<'_>>, _: &dyn Caller) -> Result<(), Fault> {
        Ok(())
    }
}

/// Which piece of a line belongs to which argument.
#[derive(Debug)]
pub struct Assigned<'a> {
    /// The argument by its number in the description, and its piece.
    given: Vec<(usize, Token<'a>)>,
    /// The first argument with a place of its own that can still get a piece.
    pub(super) next: usize,
    /// The flag whose value has to come next.
    pub(super) awaiting: Option<usize>,
    /// The argument that takes the rest of the line, and where that starts.
    pub(super) rest: Option<(usize, usize)>,
    /// Whether `--` came: no more flags.
    pub(super) ended: bool,
}

impl Assigned<'_> {
    pub(super) fn has(&self, param: usize) -> bool {
        self.given.iter().any(|&(given, _)| given == param)
    }
}

/// Gives a command its arguments one after the other.
#[derive(Debug)]
pub struct Reader<'a> {
    given: Vec<(usize, Token<'a>)>,
    next: usize,
    caller: Whoever<'a>,
}

struct Whoever<'a>(&'a dyn Caller);

impl Debug for Whoever<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Caller")
    }
}

impl<'a> Reader<'a> {
    /// Finds out which piece of the line belongs to which argument. Nothing is read yet, but
    /// everything that is missing or too much is an error here.
    pub fn new(
        params: &[Param],
        line: &'a str,
        caller: &'a dyn Caller,
    ) -> Result<Reader<'a>, Fault> {
        let tokens = split(line);
        let assigned = assign(params, line, &tokens, 0, caller)?;
        if let Some(letter) = assigned
            .awaiting
            .and_then(|flag| params[flag].shape.role().letter())
        {
            return Err(Fault::end(
                Message::new("common.flag-value").arg(format!("-{letter}")),
            ));
        }
        for (index, param) in params.iter().enumerate() {
            if param.shape.role() == Role::Required && !assigned.has(index) {
                return Err(Fault::end(Message::new("common.missing").arg(param.name)));
            }
        }
        Ok(Reader {
            given: assigned.given,
            next: 0,
            caller: Whoever(caller),
        })
    }

    /// Reads the next argument of the description.
    pub fn next<F: Form>(&mut self, form: &F) -> Result<F::Out, Fault> {
        let index = self.next;
        self.next += 1;
        let mut given = self.given.iter().filter(|(param, _)| *param == index);
        form.read(&mut given.by_ref().map(|&(_, token)| token), self.caller.0)
    }
}

/// A valid line with another value for the argument `name`; `None` if there is no such argument.
pub fn with_value(
    params: &[Param],
    line: &str,
    (name, value): (&str, &str),
    caller: &dyn Caller,
) -> Option<String> {
    let wanted = params.iter().position(|param| param.name == name)?;
    let tokens = split(line);
    let given = assign(params, line, &tokens, 0, caller).ok()?.given;
    let mut changed = line.to_owned();
    if let Some((_, token)) = given.iter().find(|(param, _)| *param == wanted) {
        changed.replace_range(token.start..token.end(), value);
        return Some(changed);
    }
    // In front of the arguments behind it.
    let has_place = |param: usize| params[param].shape.role().letter().is_none();
    let later = given
        .iter()
        .filter(|&&(param, _)| param > wanted && has_place(param))
        .map(|(_, token)| token.start)
        .min();
    match later {
        Some(at) => changed.insert_str(at, &format!("{value} ")),
        None => changed = format!("{} {value}", line.trim_end()),
    }
    Some(changed)
}

/// What a piece of a line is, seen from the flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    /// `-a` or `-abc`.
    Flags,
    /// The value of the flag before.
    Value(usize),
    /// `--`.
    End,
    /// Everything else.
    Plain,
}

/// Whether a piece is made of flags. `-5` is a number and `-(x)` an expression.
pub(super) fn is_flags(raw: &str) -> bool {
    raw.strip_prefix('-').is_some_and(|letters| {
        !letters.is_empty() && letters.bytes().all(|b| b.is_ascii_alphabetic())
    })
}

fn flag(params: &[Param], letter: char) -> Option<usize> {
    params
        .iter()
        .position(|param| param.shape.role().letter() == Some(letter))
}

/// The arguments whose values follow a piece made of flags.
fn values<'a>(params: &'a [Param], raw: &'a str) -> impl Iterator<Item = usize> + 'a {
    raw.chars()
        .skip(1)
        .filter_map(|letter| flag(params, letter))
        .filter(|&param| matches!(params[param].shape.role(), Role::Setting(_)))
}

fn classify(params: &[Param], tokens: &[Token<'_>]) -> Vec<Class> {
    let mut classes = Vec::with_capacity(tokens.len());
    let mut awaited: Vec<usize> = Vec::new();
    let mut ended = false;
    for token in tokens {
        classes.push(if let Some(param) = awaited.pop() {
            Class::Value(param)
        } else if ended {
            Class::Plain
        } else if token.raw == "--" {
            ended = true;
            Class::End
        } else if is_flags(token.raw) {
            awaited.extend(values(params, token.raw));
            awaited.reverse();
            Class::Flags
        } else {
            Class::Plain
        });
    }
    classes
}

/// Gives every piece to an argument. `coming` more pieces are expected behind them.
pub(super) fn assign<'a>(
    params: &[Param],
    line: &'a str,
    tokens: &[Token<'a>],
    coming: usize,
    caller: &dyn Caller,
) -> Result<Assigned<'a>, Fault> {
    let classes = classify(params, tokens);
    let mut left = coming + classes.iter().filter(|&&c| c == Class::Plain).count();
    let mut out = Assigned {
        given: Vec::with_capacity(tokens.len()),
        next: 0,
        awaiting: None,
        rest: None,
        ended: false,
    };
    let mut awaited = Vec::new();
    for (index, (token, class)) in tokens.iter().zip(classes).enumerate() {
        match class {
            Class::End => out.ended = true,
            Class::Value(param) => {
                check_closed(token)?;
                awaited.retain(|&other| other != param);
                out.given.push((param, *token));
            }
            Class::Flags => {
                for (at, letter) in token.raw.char_indices().skip(1) {
                    let Some(param) = flag(params, letter) else {
                        let at = token.start + at;
                        let what = Message::new("common.unknown-flag").arg(format!("-{letter}"));
                        return Err(Fault::new(at..at + 1, what));
                    };
                    if matches!(params[param].shape.role(), Role::Setting(_)) {
                        awaited.push(param);
                    } else {
                        out.given.push((param, *token));
                    }
                }
            }
            Class::Plain => {
                let Some(param) = pick(params, out.next, &token.text(), left, caller) else {
                    let what = Message::new("common.surplus");
                    return Err(Fault::new(token.start..token.end(), what));
                };
                let rest = params[param].shape.kind().map_or(Rest::No, AnyKind::rest);
                if rest != Rest::No {
                    out.rest = Some((param, token.start));
                    take_rest(params, line, &tokens[index..], (param, rest), &mut out);
                    return Ok(out);
                }
                check_closed(token)?;
                out.given.push((param, *token));
                let many = params[param].shape.role() == Role::Many;
                out.next = if many { param } else { param + 1 };
                left -= 1;
            }
        }
    }
    out.awaiting = awaited.first().copied();
    Ok(out)
}

fn check_closed(token: &Token<'_>) -> Result<(), Fault> {
    match token.open {
        None => Ok(()),
        Some(at) => Err(Fault::new(at..at + 1, Message::new("common.unclosed"))),
    }
}

/// The argument from `next` on that a piece belongs to. Optional ones are left out when all
/// pieces are needed for the required ones, and when only a later one takes the text.
fn pick(
    params: &[Param],
    next: usize,
    text: &str,
    left: usize,
    caller: &dyn Caller,
) -> Option<usize> {
    let placed = |from: usize| {
        params
            .iter()
            .enumerate()
            .skip(from)
            .filter(|(_, param)| param.shape.role().letter().is_none())
    };
    let fits = |param: &Param| {
        param
            .shape
            .kind()
            .is_some_and(|kind| kind.fits(text, caller))
    };
    placed(next)
        .find(|&(index, param)| {
            if param.shape.role() == Role::Required {
                return true;
            }
            let needed = placed(index + 1)
                .filter(|(_, later)| later.shape.role() == Role::Required)
                .count();
            if left <= needed {
                return false;
            }
            fits(param) || {
                let mut required = false;
                !placed(index + 1)
                    .take_while(|(_, later)| {
                        !std::mem::replace(&mut required, later.shape.role() == Role::Required)
                    })
                    .any(|(_, later)| fits(later))
            }
        })
        .map(|(index, _)| index)
}

/// Gives the rest of the line to the argument `param`, except for flags at the very end.
fn take_rest<'a>(
    params: &[Param],
    line: &'a str,
    tokens: &[Token<'a>],
    (param, rest): (usize, Rest),
    out: &mut Assigned<'a>,
) {
    let Some(first) = tokens.first() else { return };
    let text = &line[first.start..];
    let flags = if rest == Rest::ButFlags && !out.ended {
        flags_at_the_end(params, text, tokens, param)
    } else {
        tokens.len()
    };
    let end = tokens[flags - 1].end();
    out.given.push((
        param,
        if flags == 1 && rest == Rest::ButFlags && first.open.is_none() {
            *first
        } else {
            Token {
                start: first.start,
                raw: &line[first.start..end],
                open: None,
                verbatim: true,
            }
        },
    ));
    let mut awaited: Vec<usize> = Vec::new();
    for token in &tokens[flags..] {
        if let Some(param) = awaited.pop() {
            out.given.push((param, *token));
            continue;
        }
        for param in token.raw.chars().skip(1).filter_map(|l| flag(params, l)) {
            if !matches!(params[param].shape.role(), Role::Setting(_)) {
                out.given.push((param, *token));
            }
        }
        awaited.extend(values(params, token.raw));
        awaited.reverse();
    }
}

/// From which piece on, but never the first, there are only flags and their values.
fn flags_at_the_end(params: &[Param], text: &str, tokens: &[Token<'_>], param: usize) -> usize {
    let kind = params[param].shape.kind();
    let ours = |raw: &str| {
        is_flags(raw)
            && raw.chars().skip(1).all(|letter| {
                flag(params, letter).is_some()
                    && !kind.is_some_and(|kind| kind.keeps_flag(text, letter))
            })
    };
    // From the back: whether everything from a piece on is flags.
    let mut only_flags = vec![false; tokens.len() + 1];
    only_flags[tokens.len()] = true;
    for index in (1..tokens.len()).rev() {
        let raw = tokens[index].raw;
        only_flags[index] = ours(raw) && {
            let behind = index + 1 + values(params, raw).count();
            only_flags.get(behind).copied().unwrap_or(false)
        };
    }
    only_flags
        .iter()
        .position(|&only| only)
        .unwrap_or(tokens.len())
}

#[cfg(test)]
mod tests {
    use super::super::kind::{
        Choice, CommandLine, Diagonals, OneDirection, PAGE, SWITCH, Whole, Word, Words,
    };
    use super::super::testing::{Somebody, pick};
    use super::*;
    use souledit_core::common::testing::Rng;

    const CONSOLE: Somebody = Somebody { body: None };

    /// Declares arguments and shows what a line gives, or the marked fault.
    macro_rules! shown {
        ($line:expr, { $($field:ident: $out:ty = $form:expr),* $(,)? }) => {{
            arguments! { struct Input { $($field: $out = $form),* } }
            let line: &str = $line;
            match Reader::new(Input::PARAMS, line, &CONSOLE).and_then(|mut r| Input::read(&mut r)) {
                Ok(input) => {
                    let mut out: Vec<String> = Vec::new();
                    $(out.push(format!("{:?}", input.$field));)*
                    out.join(" ")
                }
                Err(fault) => {
                    let marked = fault.mark("", line).render(&|_| Some("<".into()));
                    format!("{} |{}", fault.what.render(&|_| None), marked.trim_start())
                }
            }
        }};
    }

    fn set(line: &str) -> String {
        shown!(line, {
            pattern: String = Required(Word),
            count: u32 = Or(Whole(1, 9), "1"),
            page: Option<usize> = Setting('p', PAGE),
            air: bool = Switch('a'),
            entities: bool = Switch('e'),
            _force: () = Ignored('f'),
        })
    }

    #[test]
    fn flags_stand_anywhere_and_together() {
        assert_eq!(set("stone"), r#""stone" 1 None false false ()"#);
        for line in [
            "-ae -p 2 stone 3",
            "stone -p 2 3 -ea",
            "stone -aep 2 3",
            "-f stone 3 -a -e -p 2",
        ] {
            assert_eq!(set(line), r#""stone" 3 Some(2) true true ()"#, "{line}");
        }
        assert_eq!(set("-- -a"), r#""-a" 1 None false false ()"#);
        assert_eq!(set("-5"), r#""-5" 1 None false false ()"#);
    }

    #[test]
    fn faults_name_their_place() {
        assert_eq!(set(""), "common.missing |<");
        assert_eq!(set("stone -ax"), "common.unknown-flag |stone -ax<");
        assert_eq!(set("stone 3 b -a"), "common.surplus |stone 3 b< -a");
        assert_eq!(set("stone 12 -a"), "common.out-of-range |stone 12< -a");
        assert_eq!(set("stone -p"), "common.flag-value |stone -p<");
        assert_eq!(set("stone -p x 2"), "common.not-whole |stone -p x< 2");
        assert_eq!(set("a[b c"), "common.unclosed |a[<b c");
    }

    #[test]
    fn optional_arguments_step_back_for_required_ones() {
        let replace = |line: &str| shown!(line, { from: Option<String> = Optional(Word), to: String = Required(Word) });
        assert_eq!(replace("stone"), r#"None "stone""#);
        assert_eq!(replace("dirt stone"), r#"Some("dirt") "stone""#);
    }

    #[test]
    fn optional_arguments_step_back_for_what_fits_better() {
        let perf = |line: &str| {
            shown!(line, {
                effect: Option<u8> = Optional(Choice(&[(&["neighbors"], 1)])),
                on: Option<bool> = Optional(SWITCH),
            })
        };
        assert_eq!(perf("on"), "None Some(true)");
        assert_eq!(perf("neighbors off"), "Some(1) Some(false)");
        assert_eq!(perf("light"), "common.not-in-list |light<");
        let stack = |line: &str| {
            shown!(line, {
                count: u32 = Or(Whole(1, 99), "1"),
                to: Vec<i32> = Many(Whole(0, 9)),
                way: bool = Switch('w'),
            })
        };
        assert_eq!(stack("5 1 -w 2 3"), "5 [1, 2, 3] true");
        // A fault of a default stands at the end.
        let me = |line: &str| shown!(line, { way: super::super::direction::Direction = Or(OneDirection(Diagonals::No), "me") });
        assert_eq!(me(""), "common.needs-view |<");
    }

    #[test]
    fn the_last_text_takes_the_rest_but_not_the_flags_at_the_end() {
        let generate = |line: &str| {
            shown!(line, {
                pattern: String = Required(Word),
                expression: String = Required(Words),
                hollow: bool = Switch('h'),
                page: Option<usize> = Setting('p', PAGE),
            })
        };
        assert_eq!(
            generate("stone x^2 + z^2 < 1 -h"),
            r#""stone" "x^2 + z^2 < 1" true None"#
        );
        assert_eq!(
            generate("-h stone (x -h) -h y"),
            r#""stone" "(x -h) -h y" true None"#
        );
        assert_eq!(
            generate("stone x  -x -hp 3"),
            r#""stone" "x  -x" true Some(3)"#
        );
        assert_eq!(generate("stone 'x y' -h"), r#""stone" "x y" true None"#);
        assert_eq!(generate("stone -- -x -h"), r#""stone" "-x -h" false None"#);
        assert_eq!(generate("stone :( -y"), r#""stone" ":( -y" false None"#);
        assert_eq!(generate("stone -x"), "common.unknown-flag |stone -x<");
    }

    #[test]
    fn a_command_line_keeps_everything() {
        let bind = |line: &str| shown!(line, { command: String = Required(CommandLine), all: bool = Switch('a') });
        assert_eq!(bind("-a /say 'x' -a"), r#""/say 'x' -a" true"#);
    }

    #[test]
    fn one_value_of_a_line_can_be_replaced() {
        arguments! {
            #[allow(dead_code, reason = "only the description is read")]
            struct Input {
                pattern: String = Required(Word),
                radius: u32 = Or(Whole(0, 99), "2"),
                times: u32 = Or(Whole(0, 99), "4"),
                mask: Option<&'static str> = Optional(Choice(&[(&["wool"], "wool")])),
                hollow: bool = Switch('h'),
            }
        }
        let with = |line: &str, name: &str, value: &str| {
            with_value(Input::PARAMS, line, (name, value), &CONSOLE).unwrap()
        };
        assert_eq!(with("-h stone 3 7", "radius", "5"), "-h stone 5 7");
        assert_eq!(with("stone -h", "radius", "5"), "stone -h 5");
        assert_eq!(with("stone wool", "radius", "5"), "stone 5 wool");
        assert_eq!(with("'a b' 3", "pattern", "\"c d\""), "\"c d\" 3");
        let other = with_value(Input::PARAMS, "stone", ("height", "5"), &CONSOLE);
        assert_eq!(other, None);
    }

    #[test]
    fn random_lines_do_no_harm() {
        const PIECES: [&str; 16] = [
            "-", "--", "a", "p", "\"", "'", "\\", "[", "]", "{", " ", " ", "é", "3", "-a", "-p",
        ];
        let mut random = Rng::new(28);
        for _ in 0..20_000 {
            let line: String = (0..random.below(12))
                .map(|_| pick(&mut random, &PIECES))
                .collect();
            set(&line);
            shown!(&line, {
                a: Option<u32> = Optional(Whole(1, 9)),
                rest: Option<String> = Optional(Words),
                page: Option<usize> = Setting('p', PAGE),
                q: Option<usize> = Setting('a', PAGE),
            });
        }
    }
}
